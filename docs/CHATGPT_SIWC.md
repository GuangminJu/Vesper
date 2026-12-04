# Sign in with ChatGPT

Vesper's Windows desktop client follows OpenAI's open-source Sign in with ChatGPT (SIWC) token-sharing example. It uses the public dynamic-registration client ID, opens the system browser, binds a random loopback callback, validates state and PKCE, and validates the returned ID token before storing an account.

The initial authorization requests these scopes:

```text
openid profile email offline_access resource.invoke chatgpt.tokens.use.direct
```

Credential storage is local to the current Windows user and protected with DPAPI. The UI only receives account metadata. Tokens are not returned over JSON-RPC or written to application logs. Signing out removes the local account and attempts issuer revocation.

Vesper's unit tests use a local mock issuer and a test-only signing key under `crates/zf-desktop/tests/fixtures/`. They do not make real account requests. A real ChatGPT sign-in depends on OpenAI's authorization service accepting this independently distributed client and its dynamic registration; this has not been verified for the public Vesper release.

Reference: [OpenAI Sign in with ChatGPT: Open-source token sharing](https://developers.openai.com/siwc/token-sharing-open-source/sign-in).
