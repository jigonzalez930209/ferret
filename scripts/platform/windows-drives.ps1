# Tries deleting on two real drives: one with FAT, and one of the network, that has no
# recycle bin. It needs an administrator, and is meant for the machines of the CI.
$ErrorActionPreference = 'Stop'
$work = Join-Path $env:RUNNER_TEMP 'drives'
New-Item -ItemType Directory -Force "$work\shared" | Out-Null

$disk = "$work\fat.vhd"
@"
create vdisk file="$disk" maximum=128 type=expandable
select vdisk file="$disk"
attach vdisk
create partition primary
format fs=fat32 quick label=FERRETFAT
assign letter=T
"@ | Set-Content -Encoding ascii "$work\make.txt"
diskpart /s "$work\make.txt"
if ($LASTEXITCODE) { throw 'the drive with FAT could not be made' }

New-SmbShare -Name ferretshare -Path "$work\shared" -FullAccess "$env:USERDOMAIN\$env:USERNAME" | Out-Null
net use U: \\localhost\ferretshare
if ($LASTEXITCODE) { throw 'the drive of the network could not be made' }

try {
    $env:FERRET_FAT = 'T:\'
    $env:FERRET_NO_BIN = 'U:\'
    cargo test -p ferret-core --lib ops:: -- --nocapture --test-threads=1
    $code = $LASTEXITCODE
    # A cloud that is not there, made as OneDrive makes its folder.
    $cloud = "$work\cloud"
    cargo run -p ferret-confine --example fake_cloud -- make $cloud
    if ($LASTEXITCODE) { throw 'the folder of the cloud could not be made' }
    try {
        $env:FERRET_CLOUD = $cloud
        $env:OneDrive = $cloud
        cargo test -p ferret-core --lib cloud:: -- --nocapture
        if ($LASTEXITCODE) { $code = $LASTEXITCODE }
    } finally {
        cargo run -p ferret-confine --example fake_cloud -- remove $cloud
    }
} finally {
    net use U: /delete /y
    Remove-SmbShare -Name ferretshare -Force
    "select vdisk file=`"$disk`"`r`ndetach vdisk" | Set-Content -Encoding ascii "$work\undo.txt"
    diskpart /s "$work\undo.txt"
}
exit $code
