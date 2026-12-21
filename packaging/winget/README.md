# winget

Manifests are generated per release by `.github/workflows/distribute.yml`
(`winget-releaser` → PR to microsoft/winget-pkgs). The **first** version of a package
must be submitted manually:

```
winget install wingetcreate
wingetcreate new https://github.com/jigonzalez930209/ferret/releases/download/vX.Y.Z/ferret-rs-X.Y.Z-windows-x86_64-setup.exe
```

Use PackageIdentifier `JoseIvan.Ferret` (or any `Publisher.Package`), installer type `nsis`,
scope `user`, then submit the PR. Afterwards set the same id in the `WINGET_ID` repo variable.
