/* Minimal Wasmtime WASI launcher. All Vesper host capabilities remain in Rust. */
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <wasmtime.h>

static int report(wasmtime_error_t *error, wasm_trap_t *trap) {
    if (error == NULL && trap == NULL) return 0;
    wasm_name_t text;
    int status = 1;
    if (error != NULL) {
        if (wasmtime_error_exit_status(error, &status)) {
            wasmtime_error_delete(error);
            return status;
        }
        wasmtime_error_message(error, &text);
        wasmtime_error_delete(error);
    } else {
        wasm_trap_message(trap, &text);
        wasm_trap_delete(trap);
    }
    fwrite(text.data, 1, text.size, stderr);
    wasm_name_delete(&text);
    return status;
}

int wmain(int argc, wchar_t **argv) {
    if (argc != 3) return 2;
    char scratch[32768];
    if (!WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, argv[1], -1, scratch,
                            sizeof(scratch), NULL, NULL)) return 2;
    FILE *file = _wfopen(argv[2], L"rb");
    if (!file) return 2;
    if (fseek(file, 0, SEEK_END)) return 2;
    long size = ftell(file);
    if (size <= 0 || size > 64 * 1024 * 1024 || fseek(file, 0, SEEK_SET)) return 2;
    uint8_t *bytes = malloc(size);
    if (!bytes || fread(bytes, 1, size, file) != (size_t)size) return 2;
    fclose(file);

    wasm_config_t *config = wasm_config_new();
    wasmtime_config_consume_fuel_set(config, true);
    wasm_engine_t *engine = wasm_engine_new_with_config(config);
    wasmtime_module_t *module = NULL;
    wasmtime_error_t *error = wasmtime_module_new(engine, bytes, size, &module);
    free(bytes);
    if (error) return report(error, NULL);

    wasmtime_store_t *store = wasmtime_store_new(engine, NULL, NULL);
    wasmtime_store_limiter(store, 268435456, 10000, 1, 2, 1);
    wasmtime_context_t *context = wasmtime_store_context(store);
    error = wasmtime_context_set_fuel(context, 8000000000ULL);
    if (error) return report(error, NULL);
    wasi_config_t *wasi = wasi_config_new();
    const char *guest_args[] = {"python", "-B", "-S", "-P", "/guest/bridge.py"};
    const char *names[] = {"PYTHONHOME"};
    const char *values[] = {"/guest/py"};
    if (!wasi_config_set_argv(wasi, 5, guest_args)
        || !wasi_config_set_env(wasi, 1, names, values)
        || !wasi_config_preopen_dir(wasi, scratch, "/guest", false)) return 2;
    wasi_config_inherit_stdin(wasi);
    wasi_config_inherit_stdout(wasi);
    wasi_config_inherit_stderr(wasi);
    error = wasmtime_context_set_wasi(context, wasi);
    if (error) return report(error, NULL);

    wasmtime_linker_t *linker = wasmtime_linker_new(engine);
    error = wasmtime_linker_define_wasi(linker);
    if (error) return report(error, NULL);
    wasm_trap_t *trap = NULL;
    wasmtime_instance_t instance;
    error = wasmtime_linker_instantiate(linker, context, module, &instance, &trap);
    if (error || trap) return report(error, trap);
    wasmtime_extern_t start;
    if (!wasmtime_instance_export_get(context, &instance, "_start", 6, &start)
        || start.kind != WASMTIME_EXTERN_FUNC) return 2;
    error = wasmtime_func_call(context, &start.of.func, NULL, 0, NULL, 0, &trap);
    int status = report(error, trap);
    wasmtime_linker_delete(linker);
    wasmtime_store_delete(store);
    wasmtime_module_delete(module);
    wasm_engine_delete(engine);
    return status;
}
