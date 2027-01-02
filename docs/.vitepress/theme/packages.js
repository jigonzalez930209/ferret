// Which packages of a release are for the computer that is looking at the page.

export function system(userAgent, platform = '', architecture = '') {
  const all = `${userAgent} ${platform}`
  if (/android|iphone|ipad/i.test(all)) return null
  // Every Mac says "Intel" in its browser: there are only packages for Apple silicon.
  if (/mac os|macintosh/i.test(all)) return { os: 'macos', arch: 'aarch64' }
  const os = /windows/i.test(all) ? 'windows' : /linux/i.test(all) ? 'linux' : null
  if (!os) return null
  const arm = /aarch64|arm64/i.test(all) || architecture === 'arm'
  return { os, arch: arm ? 'aarch64' : 'x86_64' }
}

// The endings of the names, the one most people want first.
function endings({ os, arch }) {
  if (os === 'windows') {
    return [
      [`windows-${arch}-setup.exe`, 'setup.exe'],
      [`windows-${arch}.msi`, '.msi'],
      [`windows-${arch}.zip`, '.zip'],
    ]
  }
  if (os === 'macos') {
    return ['dmg', 'pkg', 'zip'].map((kind) => [`macos-${arch}.${kind}`, `.${kind}`])
  }
  const arm = arch === 'aarch64'
  return [
    [arm ? '_arm64.deb' : '_amd64.deb', '.deb'],
    [`.${arch}.rpm`, '.rpm'],
    [`linux-${arch}.AppImage`, 'AppImage'],
    [`linux-${arch}.flatpak`, 'Flatpak'],
    [`linux-${arch}.tar.gz`, '.tar.gz'],
  ]
}

export function packages(computer, assets) {
  return endings(computer).flatMap(([ending, label]) => {
    const asset = assets.find((a) => a.name.endsWith(ending))
    return asset ? [{ label, name: asset.name, url: asset.browser_download_url }] : []
  })
}
