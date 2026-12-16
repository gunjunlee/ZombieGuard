// The Windows headless process must not link MXC's desktop shell imports.
fn main() -> anyhow::Result<()> {
    anyhow::ensure!(
        std::env::args_os().skip(1).eq(["--worker"]),
        "expected scanner worker mode"
    );
    secure_zombie_buddy::sandbox::scan::worker()
}
