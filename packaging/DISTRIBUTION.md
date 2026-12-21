# Distribution channels (all free)

Automated by `.github/workflows/distribute.yml` after each stable GitHub Release.

| Channel | One-time setup | Repo config |
|---|---|---|
| winget | First PR by hand (`packaging/winget/README.md`) | var `WINGET_ID`, secret `WINGET_TOKEN` |
| AUR `ferret-rs-bin` | AUR account + SSH key, push empty pkg | var `AUR_ENABLED=true`, `AUR_USER`, `AUR_EMAIL`, secret `AUR_SSH_PRIVATE_KEY` |
| Flathub | PR to flathub/flathub (`packaging/flathub/README.md`) | none (artifact `flathub`) |
| apt + dnf repo | `gpg --quick-gen-key "Ferret Repo" rsa4096 sign never`, export private key | var `REPO_ENABLED=true`, secret `REPO_GPG_PRIVATE_KEY` |
| Snap Store | `snapcraft register ferret-rs`, request classic on forum.snapcraft.io, `snapcraft export-login` | var `SNAP_ENABLED=true`, secret `SNAPCRAFT_STORE_CREDENTIALS` |
| Fedora COPR | Create project at copr.fedorainfracloud.org, new build from `packaging/copr/ferret-rs.spec` (SCM or URL); enable webhook | — |

User install snippets:

```
# apt
curl -fsSL https://raw.githubusercontent.com/jigonzalez930209/ferret/pkg-repo/ferret.gpg | sudo tee /etc/apt/keyrings/ferret.gpg >/dev/null
echo "deb [signed-by=/etc/apt/keyrings/ferret.gpg] https://raw.githubusercontent.com/jigonzalez930209/ferret/pkg-repo/apt stable main" | sudo tee /etc/apt/sources.list.d/ferret.list
sudo apt update && sudo apt install ferret-rs
# dnf
sudo curl -o /etc/yum.repos.d/ferret.repo https://raw.githubusercontent.com/jigonzalez930209/ferret/pkg-repo/ferret.repo && sudo dnf install ferret-rs
# arch
yay -S ferret-rs-bin     # winget: winget install <WINGET_ID>
```

Microsoft Store is intentionally not covered: it needs a paid Partner Center account.
