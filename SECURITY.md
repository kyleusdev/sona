# Security Policy

## Supported Versions

Security fixes are applied to the latest published release on the `main` branch.

| Version | Supported |
| :--- | :--- |
| `0.1.x` | Yes |

## Privacy & Local Storage Guarantees

- Sona collects **zero telemetry** and contains no analytics SDKs.
- All configuration (`config.toml`), playlists, caches, logs, and optional YouTube Music session cookies (`%APPDATA%\Sona\data\ytm_cookies.txt`) remain strictly on your local machine.
- The optional **Sign in with Google** window uses an ephemeral WebView2 profile that is deleted immediately upon closing, and signing out removes both RustyPipe auth data and `ytm_cookies.txt`.
- Listen Together rooms never proxy audio streams or personal account credentials; only playback metadata, timestamps, and chat messages are exchanged with the room worker.

## Reporting a Vulnerability

If you discover a security vulnerability (such as arbitrary command execution, unsafe file handling, updater integrity issues, or credential leakage):

1. **Do not** open a public GitHub issue with exploit details.
2. Report it privately using [**GitHub Private Vulnerability Reporting**](https://github.com/kyleusdev/sona/security/advisories/new) on this repository.
3. Include steps to reproduce, affected version, and any relevant details.

We will acknowledge receipt promptly and coordinate a fix before public disclosure.
