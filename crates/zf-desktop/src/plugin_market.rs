use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::{json, Value};
use zf_core::{Config, Error, Result};
use zf_plugins::packages::{
    bounded_bytes, digest, safe_component, valid_id, InstalledPackage, PackageInfo, PackageStore,
    PackagedSkill, PythonGrants, MAX_PACKAGE_BYTES, PACKAGE_MUTATIONS, SKILL_PERMISSION,
};

const MAX_SKILL_BYTES: usize = 128 * 1024;
const MAX_TEXT_BYTES: usize = 256 * 1024;
const MAX_CATALOG_ITEMS: usize = 64;
const MAX_PENDING: usize = 4;
const PREVIEW_TTL: Duration = Duration::from_secs(600);
const LEGACY_CAPS: &[&str] = &[
    "tool.register",
    "log.write",
    "plugin.manage",
    "net.fetch",
    "ui.mount",
    "event.listen",
    "store.write",
    "http.route",
    "event.use",
    "store.rw",
    "schedule.every",
];

pub(crate) fn python_sources(bytes: &[u8]) -> Result<(String, BTreeMap<String, Vec<u8>>)> {
    inspect(bytes)?;
    let end = bytes
        .windows(2)
        .rposition(|window| window == b"\n{")
        .ok_or_else(|| invalid("missing zplug footer"))?;
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes[..end]))
        .map_err(|error| invalid(error.to_string()))?;
    let manifest: Manifest = serde_json::from_slice(&read_zip_entry(
        zip.by_name("manifest.json")
            .map_err(|error| invalid(error.to_string()))?,
        64 * 1024,
    )?)?;
    let entry = manifest.entry.ok_or_else(|| invalid("no Python entry"))?.py;
    let mut sources = BTreeMap::new();
    let mut size = 0;
    for index in 0..zip.len() {
        let file = zip
            .by_index(index)
            .map_err(|error| invalid(error.to_string()))?;
        let name = std::str::from_utf8(file.name_raw())
            .map_err(|_| invalid("ZIP entry name must be UTF-8"))?;
        if file.is_file() && name.ends_with(".py") {
            let name = name.to_owned();
            let source = read_zip_entry(file, 1024 * 1024)?;
            size += source.len();
            if size > 4 * 1024 * 1024 {
                return Err(invalid("Python package exceeds its source limit"));
            }
            sources.insert(name, source);
        }
    }
    if !sources.contains_key(&entry) {
        return Err(invalid("Python entry filename must match case"));
    }
    Ok((entry, sources))
}

#[derive(Deserialize)]
struct Footer {
    sha256: String,
    manifest_sha256: String,
    plugin: String,
    format: String,
}

#[derive(Deserialize)]
struct Manifest {
    id: String,
    spec: u8,
    name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    entry: Option<LegacyEntry>,
    #[serde(default)]
    capabilities: BTreeSet<String>,
}

#[derive(Deserialize)]
struct LegacyEntry {
    py: String,
}

fn invalid(reason: impl Into<String>) -> Error {
    Error::InvalidRequest(reason.into())
}

fn read_zip_entry(file: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid("plugin entry exceeds its size limit"));
    }
    Ok(bytes)
}

fn inspect(bytes: &[u8]) -> Result<InstalledPackage> {
    if bytes.len() > MAX_PACKAGE_BYTES {
        return Err(invalid("zplug packages may be at most 10 MiB"));
    }
    let split = bytes
        .windows(2)
        .rposition(|window| window == b"\n{")
        .filter(|split| bytes.len() - split <= 4096)
        .ok_or_else(|| invalid("zplug@1 footer missing"))?;
    let (archive, footer) = (&bytes[..split], &bytes[split + 1..]);
    let footer: Footer = serde_json::from_slice(footer)?;
    if footer.format != "zplug@1" || footer.sha256 != digest(archive) {
        return Err(invalid("zplug archive checksum mismatch"));
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(archive))
        .map_err(|error| invalid(format!("invalid zplug ZIP: {error}")))?;
    if zip.len() > 512 {
        return Err(invalid("zplug contains too many entries"));
    }
    let mut names = BTreeMap::new();
    let mut manifest = None;
    let mut skills = BTreeMap::new();
    let mut declared_size = 0_u64;
    let mut text_size = 0;
    for index in 0..zip.len() {
        let file = zip
            .by_index(index)
            .map_err(|error| invalid(format!("invalid ZIP entry: {error}")))?;
        let name = std::str::from_utf8(file.name_raw())
            .map_err(|_| invalid("ZIP entry name must be UTF-8"))?;
        let directory = file.is_dir();
        let name = if directory {
            name.strip_suffix('/').unwrap_or(name)
        } else {
            name
        };
        if name.len() > 240
            || !name.split('/').all(safe_component)
            || file.is_symlink()
            || file
                .unix_mode()
                .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o040000 | 0o100000))
        {
            return Err(invalid("unsafe zplug entry path or type"));
        }
        if names.insert(name.to_lowercase(), directory).is_some() {
            return Err(invalid("duplicate zplug entries"));
        }
        declared_size = declared_size
            .checked_add(file.size())
            .ok_or_else(|| invalid("ZIP size overflow"))?;
        if declared_size > 64 * 1024 * 1024 {
            return Err(invalid("zplug expanded size exceeds 64 MiB"));
        }
        if directory {
            continue;
        }
        if name == "manifest.json" {
            manifest = Some(read_zip_entry(file, 64 * 1024)?);
        } else if let Some(id) = name
            .strip_prefix("skills/")
            .and_then(|name| name.strip_suffix("/SKILL.md"))
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= 80
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            })
        {
            let id = id.to_owned();
            let text = String::from_utf8(read_zip_entry(file, MAX_SKILL_BYTES)?)
                .map_err(|_| invalid("packaged SKILL.md must be UTF-8"))?;
            if text.trim().is_empty() {
                continue;
            }
            text_size += text.len();
            if text_size > MAX_TEXT_BYTES || skills.len() >= 32 {
                return Err(invalid("zplug skill content exceeds its limit"));
            }
            let (name, description) = skill_metadata(&id, &text);
            skills.insert(
                id,
                PackagedSkill {
                    name,
                    description,
                    text,
                },
            );
        }
    }
    for name in names.keys() {
        for (index, _) in name.match_indices('/') {
            if names.get(&name[..index]) == Some(&false) {
                return Err(invalid("a zplug path is both a file and a directory"));
            }
        }
    }
    let manifest = manifest.ok_or_else(|| invalid("zplug root manifest.json is missing"))?;
    if digest(&manifest) != footer.manifest_sha256 {
        return Err(invalid("zplug manifest checksum mismatch"));
    }
    let manifest: Manifest = serde_json::from_slice(&manifest)?;
    if manifest.spec != 1 || manifest.id != footer.plugin || !valid_id(&manifest.id) {
        return Err(invalid("invalid zplug manifest spec or plugin ID"));
    }
    if manifest
        .capabilities
        .iter()
        .any(|capability| !LEGACY_CAPS.contains(&capability.as_str()))
    {
        return Err(invalid("zplug requests an unknown capability"));
    }
    if let Some(entry) = &manifest.entry {
        if !entry.py.split('/').all(safe_component)
            || !entry.py.ends_with(".py")
            || names.get(&entry.py.to_lowercase()) != Some(&false)
        {
            return Err(invalid("zplug Python entry is missing or invalid"));
        }
    } else if skills.is_empty() {
        return Err(invalid("zplug requires a Python entry or a packaged Skill"));
    }
    let name = manifest.name.unwrap_or_else(|| manifest.id.clone());
    Ok(InstalledPackage {
        info: PackageInfo {
            id: manifest.id,
            name: name.chars().take(120).collect(),
            version: manifest
                .version
                .unwrap_or_default()
                .chars()
                .take(80)
                .collect(),
            description: manifest
                .description
                .unwrap_or_default()
                .chars()
                .take(400)
                .collect(),
            digest: digest(bytes),
            capabilities: manifest.capabilities.into_iter().collect(),
            python: manifest.entry.is_some(),
        },
        skills,
        grant_skills: false,
        python_grants: PythonGrants::default(),
        python_epoch: String::new(),
    })
}

fn skill_metadata(id: &str, text: &str) -> (String, String) {
    let mut name = id.replace(['-', '_'], " ");
    let mut description = String::new();
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next() == Some("---") {
        let header: Vec<_> = lines.take(64).collect();
        if let Some(end) = header.iter().position(|line| *line == "---") {
            for line in &header[..end] {
                if let Some((key, value)) = line.split_once(':') {
                    let value = value.trim().trim_matches(['"', '\'']);
                    match key {
                        "name" if !value.is_empty() => name = value.chars().take(120).collect(),
                        "description" => description = value.chars().take(400).collect(),
                        _ => {}
                    }
                }
            }
        }
    }
    (name, description)
}

pub struct PluginMarket {
    state: Mutex<HashMap<String, Pending>>,
}

struct Pending {
    expires: Instant,
    action: Action,
    package: InstalledPackage,
}

enum Action {
    Install {
        bytes: Vec<u8>,
        previous: Option<String>,
    },
    Grant,
    Python,
    Remove,
}

impl Default for PluginMarket {
    fn default() -> Self {
        Self {
            state: Mutex::new(HashMap::new()),
        }
    }
}

fn workspace(config: &Config) -> Result<PathBuf> {
    Ok(config.policy.workspace_root.canonicalize()?)
}

fn catalog(workspace: &Path) -> Result<Option<PathBuf>> {
    let path = workspace.join("plugins/market");
    match path.canonicalize() {
        Ok(actual) if actual == path && actual.is_dir() => Ok(Some(actual)),
        Ok(_) => Err(Error::PolicyDenied(
            "plugin market folder must not be a link".into(),
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn catalog_bytes(root: &Path, source: &str) -> Result<Vec<u8>> {
    if !safe_component(source) || !source.to_ascii_lowercase().ends_with(".zplug") {
        return Err(invalid("expected a .zplug file in the market folder"));
    }
    let path = root.join(source);
    if path.canonicalize()? != path || fs::symlink_metadata(&path)?.file_type().is_symlink() {
        return Err(Error::PolicyDenied(
            "market package must be a regular file in the market folder".into(),
        ));
    }
    bounded_bytes(&path, MAX_PACKAGE_BYTES)
}

fn details(package: &InstalledPackage) -> Value {
    let python = package.info.python
        && package
            .info
            .capabilities
            .iter()
            .any(|cap| cap == "tool.register");
    json!({
        "info":package.info,
        "skills":package.skills.keys().map(|id| format!("{}/{id}", package.info.id)).collect::<Vec<_>>(),
        "grant_skills":package.grant_skills,
        "python_configurable":python,
        "python_grants":package.python_grants,
        "permissions":package.info.capabilities.iter().map(|id| json!({"id":id,"supported":python && matches!(id.as_str(), "tool.register" | "net.fetch")}))
            .chain((!package.skills.is_empty()).then(|| json!({"id":SKILL_PERMISSION,"supported":true})))
            .collect::<Vec<_>>(),
    })
}

impl PluginMarket {
    pub fn preview_upload(&self, config: &Config, bytes: Vec<u8>) -> Result<Value> {
        let workspace = workspace(config)?;
        let store = PackageStore::new(&config.storage.data_dir, &workspace);
        self.preview_install(&store, &workspace, bytes, None)
    }

    fn preview_install(
        &self,
        store: &PackageStore,
        workspace: &Path,
        bytes: Vec<u8>,
        expected: Option<&str>,
    ) -> Result<Value> {
        let package = inspect(&bytes)?;
        if expected.is_some_and(|expected| expected != package.info.digest) {
            return Err(invalid("market package changed; refresh the catalog"));
        }
        reject_local_conflict(workspace, &package.info.id)?;
        let current = store.get(&package.info.id)?;
        if current
            .as_ref()
            .is_some_and(|current| current.info.digest == package.info.digest)
        {
            return Err(invalid("this exact version is already installed"));
        }
        let previous = current.map(|record| record.info);
        let action = Action::Install {
            bytes,
            previous: previous.as_ref().map(|info| info.digest.clone()),
        };
        self.prepare(package, action, previous)
    }

    fn prepare(
        &self,
        package: InstalledPackage,
        action: Action,
        previous: Option<PackageInfo>,
    ) -> Result<Value> {
        let now = Instant::now();
        let mut pending = self.state.lock().unwrap();
        pending.retain(|_, review| review.expires > now);
        if pending.len() >= MAX_PENDING {
            let first = pending
                .iter()
                .min_by_key(|(_, review)| review.expires)
                .map(|(token, _)| token.clone());
            if let Some(token) = first {
                pending.remove(&token);
            }
        }
        let token = uuid::Uuid::new_v4().to_string();
        let kind = match &action {
            Action::Install { previous: None, .. } => "install",
            Action::Install { .. } => "update",
            Action::Grant => "grant",
            Action::Python => "python",
            Action::Remove => "remove",
        };
        let result =
            json!({"token":token,"kind":kind,"package":details(&package),"previous":previous});
        pending.insert(
            token,
            Pending {
                expires: now + PREVIEW_TTL,
                action,
                package,
            },
        );
        Ok(result)
    }

    pub fn dispatch(&self, config: &Config, method: &str, params: Value) -> Result<Value> {
        let workspace = workspace(config)?;
        let store = PackageStore::new(&config.storage.data_dir, &workspace);
        match method {
            "plugin.market.list" => {
                let mut offers = Vec::new();
                let mut errors = Vec::new();
                if let Some(root) = catalog(&workspace)? {
                    let mut paths = fs::read_dir(&root)?
                        .flatten()
                        .filter_map(|entry| entry.file_name().into_string().ok())
                        .filter(|name| name.to_ascii_lowercase().ends_with(".zplug"))
                        .take(MAX_CATALOG_ITEMS)
                        .collect::<Vec<_>>();
                    paths.sort();
                    for source in paths {
                        match catalog_bytes(&root, &source).and_then(|bytes| inspect(&bytes)) {
                            Ok(package) => {
                                offers.push(json!({"source":source,"package":details(&package)}))
                            }
                            Err(_) => errors.push(source),
                        }
                    }
                }
                Ok(json!({
                    "root":workspace.join("plugins/market"),
                    "installed":store.list()?.iter().map(details).collect::<Vec<_>>(),
                    "offers":offers,
                    "errors":errors,
                }))
            }
            "plugin.market.preview" => {
                let root =
                    catalog(&workspace)?.ok_or_else(|| invalid("market folder is missing"))?;
                let source = required(&params, "source")?;
                let expected = required(&params, "digest")?;
                self.preview_install(
                    &store,
                    &workspace,
                    catalog_bytes(&root, source)?,
                    Some(expected),
                )
            }
            "plugin.market.review" => {
                let package = store
                    .get(required(&params, "id")?)?
                    .ok_or_else(|| invalid("plugin is not installed"))?;
                let action = match required(&params, "action")? {
                    "grant" if !package.skills.is_empty() && !package.grant_skills => Action::Grant,
                    "python"
                        if package.info.python
                            && package
                                .info
                                .capabilities
                                .iter()
                                .any(|id| id == "tool.register") =>
                    {
                        Action::Python
                    }
                    "remove" => Action::Remove,
                    _ => return Err(invalid("plugin action is unavailable")),
                };
                self.prepare(package, action, None)
            }
            "plugin.market.revoke" => {
                let _guard = self.state.lock().unwrap();
                store.set_grant(
                    required(&params, "id")?,
                    required(&params, "digest")?,
                    false,
                )?;
                Ok(json!({"saved":true}))
            }
            "plugin.market.cancel" => {
                self.state
                    .lock()
                    .unwrap()
                    .remove(required(&params, "token")?);
                Ok(json!({"cancelled":true}))
            }
            "plugin.market.apply" => {
                let mut pending = self.state.lock().unwrap();
                let Pending {
                    expires,
                    action,
                    mut package,
                } = pending
                    .remove(required(&params, "token")?)
                    .ok_or_else(|| invalid("plugin review expired; review the package again"))?;
                if Instant::now() >= expires {
                    return Err(invalid("plugin review expired"));
                }
                let grant = params["grant_skills"]
                    .as_bool()
                    .ok_or_else(|| invalid("explicit permission decision required"))?;
                if grant && package.skills.is_empty() {
                    return Err(invalid(
                        "this package does not provide a supported permission",
                    ));
                }
                let id = &package.info.id;
                let _mutations = PACKAGE_MUTATIONS.lock().unwrap();
                let epoch = uuid::Uuid::new_v4().to_string();
                match action {
                    Action::Install { bytes, previous } => {
                        reject_local_conflict(&workspace, id)?;
                        package.grant_skills = grant;
                        package.python_grants = parse_python_grants(&package, &params)?;
                        prepare_python_folder(&workspace, id, &package.python_grants)?;
                        package.python_epoch = epoch;
                        store.install(&package, &bytes, previous.as_deref())?;
                    }
                    Action::Python => {
                        let grants = parse_python_grants(&package, &params)?;
                        prepare_python_folder(&workspace, id, &grants)?;
                        store.set_python_grants(&package, grants, epoch)?;
                    }
                    Action::Grant if grant => store.set_grant(id, &package.info.digest, true)?,
                    Action::Grant => return Err(invalid("Skill permission was not granted")),
                    Action::Remove => store.uninstall(id, &package.info.digest)?,
                }
                Ok(json!({"id":id,"saved":true}))
            }
            _ => Err(Error::MethodNotFound(method.into())),
        }
    }
}

fn parse_python_grants(package: &InstalledPackage, params: &Value) -> Result<PythonGrants> {
    let Some(input) = params.get("python_grants") else {
        return Ok(PythonGrants::default());
    };
    let mut grants: PythonGrants = serde_json::from_value(input.clone())?;
    let supports = |name: &str| {
        package
            .info
            .capabilities
            .iter()
            .any(|capability| capability == name)
    };
    if grants == PythonGrants::default() {
        return Ok(grants);
    }
    if !package.info.python || !supports("tool.register") {
        return Err(invalid("this package cannot register Python tools"));
    }
    if !grants.register_tools
        && (grants.file_read || grants.file_write || !grants.network_hosts.is_empty())
    {
        return Err(invalid(
            "enable Python tools before granting broker permissions",
        ));
    }
    if grants.network_hosts.len() > 8
        || (!grants.network_hosts.is_empty() && !supports("net.fetch"))
    {
        return Err(invalid("this package did not request network permission"));
    }
    for host in &mut grants.network_hosts {
        *host = host.trim().to_ascii_lowercase();
        if !crate::plugin_sandbox::public_hostname(host) {
            return Err(invalid("enter exact public HTTPS hostname(s)"));
        }
    }
    grants.network_hosts.sort();
    grants.network_hosts.dedup();
    Ok(grants)
}

fn prepare_python_folder(workspace: &Path, id: &str, grants: &PythonGrants) -> Result<()> {
    if !grants.file_read && !grants.file_write {
        return Ok(());
    }
    let mut path = workspace.to_path_buf();
    for part in ["plugin-files", &id.to_ascii_lowercase()] {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(metadata)
                if metadata.is_dir()
                    && !metadata.file_type().is_symlink()
                    && path.canonicalize()? == path => {}
            Ok(_) => {
                return Err(Error::PolicyDenied(
                    "plugin files folder must not be a link".into(),
                ))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => fs::create_dir(&path)?,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn reject_local_conflict(workspace: &Path, id: &str) -> Result<()> {
    let root = workspace.join("plugins");
    match root.canonicalize() {
        Ok(path) if path != root || !path.is_dir() => {
            return Err(Error::PolicyDenied(
                "workspace plugins directory must not be a link".into(),
            ))
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    for entry in fs::read_dir(root)? {
        if entry?
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(id)
        {
            return Err(invalid(
                "an unmanaged workspace entry already uses this plugin ID",
            ));
        }
    }
    Ok(())
}

fn required<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid(format!("{key} is required")))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn package(version: &str, extra_path: &str, capabilities: &[&str]) -> Vec<u8> {
        let manifest = json!({
            "spec":1, "id":"fixture.market", "name":"Fixture",
            "version":version,"entry":{"py":"main.py"},"capabilities":capabilities
        })
        .to_string();
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, contents) in [
            ("manifest.json", manifest.as_str()),
            ("main.py", "raise RuntimeError('must not run')"),
            (extra_path, "---\nname: Fixture\n---\nFIXTURE_SKILL_BODY"),
        ] {
            writer.start_file(name, options).unwrap();
            writer.write_all(contents.as_bytes()).unwrap();
        }
        let mut bytes = writer.finish().unwrap().into_inner();
        let footer = json!({
            "format":"zplug@1","plugin":"fixture.market",
            "sha256":digest(&bytes),"manifest_sha256":digest(manifest.as_bytes())
        });
        bytes.push(b'\n');
        bytes.extend(footer.to_string().as_bytes());
        bytes
    }

    #[test]
    fn rejects_unsafe_archive_and_mismatched_checksums() {
        assert!(inspect(&package("1", "../SKILL.md", &[])).is_err());
        assert!(inspect(&package("1", "skills/aux/SKILL.md", &[])).is_err());
        assert!(inspect(&package("1", "skills/ok/SKILL.md", &["unknown"])).is_err());
        let mut changed = package("1", "skills/ok/SKILL.md", &[]);
        changed[10] ^= 1;
        assert!(inspect(&changed).is_err());
    }

    #[test]
    fn review_required_for_every_version_and_removal() {
        let temp = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.policy.workspace_root = temp.path().join("workspace");
        config.storage.data_dir = temp.path().join("data");
        fs::create_dir(&config.policy.workspace_root).unwrap();
        let market = PluginMarket::default();
        let run = |method: &str, params| market.dispatch(&config, method, params);
        let initial = market
            .preview_upload(
                &config,
                package("1", "skills/ok/SKILL.md", &["tool.register"]),
            )
            .unwrap();
        assert_eq!(
            initial["package"]["permissions"][0],
            json!({"id":"tool.register","supported":true})
        );
        assert!(!initial.to_string().contains("FIXTURE_SKILL_BODY"));
        assert!(run(
            "plugin.market.apply",
            json!({"token":"invalid","grant_skills":true})
        )
        .is_err());
        assert!(run("plugin.market.list", json!({})).unwrap()["installed"]
            .as_array()
            .unwrap()
            .is_empty());
        run(
            "plugin.market.apply",
            json!({"token":initial["token"],"grant_skills":true}),
        )
        .unwrap();
        assert!(run(
            "plugin.market.apply",
            json!({"token":initial["token"],"grant_skills":true})
        )
        .is_err());
        let update = market
            .preview_upload(&config, package("2", "skills/ok/SKILL.md", &["net.fetch"]))
            .unwrap();
        assert_eq!(update["kind"], "update");
        assert_eq!(update["previous"]["version"], "1");
        run(
            "plugin.market.apply",
            json!({"token":update["token"],"grant_skills":false}),
        )
        .unwrap();
        let updated = run("plugin.market.list", json!({})).unwrap();
        assert_eq!(updated["installed"][0]["grant_skills"], false);
        assert_eq!(updated["installed"][0]["info"]["version"], "2");
        let remove = run(
            "plugin.market.review",
            json!({"id":"fixture.market","action":"remove"}),
        )
        .unwrap();
        run(
            "plugin.market.apply",
            json!({"token":remove["token"],"grant_skills":false}),
        )
        .unwrap();
        assert!(run("plugin.market.list", json!({})).unwrap()["installed"]
            .as_array()
            .unwrap()
            .is_empty());
    }
}
