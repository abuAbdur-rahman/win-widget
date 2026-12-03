# Security

## Reporting a vulnerability

If GitHub shows **Report a vulnerability**, use it to report privately from the repository’s [Security Advisories page](https://github.com/abuAbdur-rahman/win-widget/security/advisories/new). If private reporting is unavailable, open an issue asking the maintainer for a private reporting channel. Keep vulnerability details, credentials, and any executable payloads out of public issues.

Include the affected version or commit, an explanation of the impact, and enough information to reproduce the issue. If a file was flagged, include its SHA-256, its source, the exact detection name if available, and the Defender action shown in Protection history.

## Release integrity

Use the [GitHub Releases page](https://github.com/abuAbdur-rahman/win-widget/releases) for published builds. Beta 1 is a portable ZIP. Beta 2 ships a Windows setup with a Minisign updater signature. The updater verifies the installer and release version before launch. Windows publisher trust requires Authenticode. See [installer and signing details](docs/installing-and-signing.md).

Microsoft Defender flagged the unsigned Alpha 3 setup artifact from build `46515730766`. The detection cause remains unconfirmed. Keep that installer unopened. Its SHA-256 was `865f3f45234c91e520e220a4e36901fce766b8a6f93856dc869af7b8876a1713`. Files can be submitted to [Microsoft for analysis](https://www.microsoft.com/en-us/wdsi/filesubmission).
