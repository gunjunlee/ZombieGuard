//! AppContainer for the game JVM and its probe, LPAC for other processes. Only new private directories receive package permissions.
//! Each run has a fresh package SID. A separate file capability is scoped
//! to one game profile and is never granted to the scanner or installer.
use super::{ContainerRequest, WaitResult};
use anyhow::{Context, Result, ensure};
use std::io;
use std::mem::{size_of, size_of_val};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, Isolation::*, *},
    System::{JobObjects::*, Threading::*, WindowsProgramming::*},
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

struct Sid(PSID);
impl Drop for Sid {
    fn drop(&mut self) {
        unsafe {
            FreeSid(self.0);
        }
    }
}

fn sid_text(sid: PSID) -> Result<String> {
    let mut buf = null_mut();
    // SAFETY: callers supply a live Windows SID. Conversion produces a NUL-terminated LocalAlloc string.
    unsafe {
        check(ConvertSidToStringSidW(sid, &mut buf))?;
        let mut n = 0;
        while *buf.add(n) != 0 {
            n += 1;
        }
        let text = String::from_utf16(std::slice::from_raw_parts(buf, n));
        LocalFree(buf.cast());
        Ok(text?)
    }
}

fn user_sid() -> Result<String> {
    // TOKEN_USER contains an interior pointer. Keep the backing buffer at a stable address.
    let mut token = null_mut();
    let mut user = [0usize; 128];
    let mut used = 0;
    unsafe {
        check(OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_QUERY,
            &mut token,
        ))?;
        let token = OwnedHandle::from_raw_handle(token);
        check(GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            user.as_mut_ptr().cast(),
            size_of_val(&user) as u32,
            &mut used,
        ))?;
        sid_text((*(user.as_ptr() as *const TOKEN_USER)).User.Sid)
    }
}

// Check a specific read bit, never owner rights. The user's grant is the
// same in both checks. Only the SID satisfying the lowbox check changes.
fn permits_read(token: &OwnedHandle, user: &str, package: &str) -> Result<bool> {
    let acl = wide(&format!("O:SYG:SYD:P(A;;0x1;;;{user})(A;;0x1;;;{package})"));
    let mut sd = null_mut();
    let mut privileges = PRIVILEGE_SET::default();
    let mut size = size_of_val(&privileges) as u32;
    let mut granted = 0;
    let mut allowed = 0;
    // SAFETY: the descriptor is owned until AccessCheck returns. No generic
    // rights are requested or present in the DACL.
    unsafe {
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            SDDL_REVISION,
            &mut sd,
            null_mut(),
        ))
        .context("ConvertStringSecurityDescriptor")?;
        let result = check(AccessCheck(
            sd,
            token.as_raw_handle(),
            1,
            &GENERIC_MAPPING::default(),
            &mut privileges,
            &mut size,
            &mut granted,
            &mut allowed,
        ));
        LocalFree(sd);
        result.context("AccessCheck")?;
    }
    ensure!(
        (allowed != 0 && granted == 1) || (allowed == 0 && granted == 0),
        "inconsistent AccessCheck result"
    );
    Ok(allowed != 0)
}

fn verify_container(process: HANDLE, package: &str, registry: &Cap, jvm: bool) -> Result<()> {
    let mut token = null_mut();
    let mut duplicate = null_mut();
    let mut container = 0u32;
    let mut used = 0;
    // SAFETY: the process remains suspended. Both token handles are owned
    // on success. AccessCheck requires an impersonation token.
    let identity = unsafe {
        check(OpenProcessToken(
            process,
            TOKEN_QUERY | TOKEN_DUPLICATE,
            &mut token,
        ))
        .context("OpenProcessToken")?;
        let token = OwnedHandle::from_raw_handle(token);
        check(GetTokenInformation(
            token.as_raw_handle(),
            TokenIsAppContainer,
            std::ptr::from_mut(&mut container).cast(),
            size_of::<u32>() as u32,
            &mut used,
        ))
        .context("GetTokenInformation(AppContainer)")?;
        ensure!(used == 4 && container == 1, "missing AppContainer token");
        check(DuplicateToken(
            token.as_raw_handle(),
            SecurityIdentification,
            &mut duplicate,
        ))
        .context("DuplicateToken")?;
        OwnedHandle::from_raw_handle(duplicate)
    };
    // Winsock may be unavailable inside LPAC. Independently reject network
    // capabilities on every suspended probe, worker and JVM.
    for kind in [
        WinCapabilityInternetClientSid,
        WinCapabilityInternetClientServerSid,
        WinCapabilityPrivateNetworkClientServerSid,
    ] {
        let mut sid = [0u32; SECURITY_MAX_SID_SIZE as usize / 4];
        let mut size = size_of_val(&sid) as u32;
        let mut granted = 0;
        // SAFETY: sid is DWORD aligned and remains live for both calls.
        unsafe {
            check(CreateWellKnownSid(
                kind,
                null_mut(),
                sid.as_mut_ptr().cast(),
                &mut size,
            ))
            .context("CreateWellKnownSid")?;
            check(CheckTokenCapability(
                identity.as_raw_handle(),
                sid.as_mut_ptr().cast(),
                &mut granted,
            ))
            .context("CheckTokenCapability")?;
        }
        ensure!(granted == 0, "unexpected network capability {kind}");
    }
    let mut granted = 0;
    // SAFETY: the derived SID and identification token live through the call.
    unsafe {
        check(CheckTokenCapability(
            identity.as_raw_handle(),
            *registry.0,
            &mut granted,
        ))
        .context("CheckTokenCapability(registryRead)")?;
    }
    ensure!((granted != 0) == jvm, "unexpected registryRead capability");
    // TokenIsLessPrivilegedAppContainer can return ERROR_INVALID_PARAMETER.
    // Only the game and its probe may use ALL APPLICATION PACKAGES resources.
    let user = user_sid().context("TokenUser")?;
    ensure!(
        permits_read(&identity, &user, package)?,
        "missing package access"
    );
    ensure!(
        permits_read(&identity, &user, "S-1-15-2-1")? == jvm,
        "unexpected AppContainer privilege level"
    );
    Ok(())
}

#[cfg(test)]
#[test]
fn ordinary_process_is_not_an_appcontainer() {
    let result = verify_container(
        unsafe { GetCurrentProcess() },
        "S-1-15-2-1",
        &named_capability("registryRead").unwrap(),
        false,
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        "missing AppContainer token"
    );
}

fn name(home: &Path) -> Result<Vec<u16>> {
    let base = home
        .parent()
        .and_then(Path::parent)
        .context("missing workspace")?;
    Ok(wide(&format!(
        "ZombieGuard.{}",
        &crate::integrity::sha256_bytes(base.as_os_str().as_encoded_bytes())[..32]
    )))
}

pub(super) struct Profile(Vec<u16>);
impl Drop for Profile {
    fn drop(&mut self) {
        unsafe {
            DeleteAppContainerProfile(self.0.as_ptr());
        }
    }
}

impl Profile {
    pub(super) fn new(root: &Path) -> Result<Self> {
        std::fs::create_dir(root)?;
        let id = name(&root.join("allowed"))?;
        let mut sid = null_mut();
        // SAFETY: strings live through the call, no capability SIDs (including networking).
        unsafe {
            let hr = CreateAppContainerProfile(
                id.as_ptr(),
                id.as_ptr(),
                id.as_ptr(),
                null(),
                0,
                &mut sid,
            );
            ensure!(hr == 0, "CreateAppContainerProfile: {hr:#x}");
        }
        let profile = Self(id);
        let package = sid_text(Sid(sid).0)?;
        private_dir(&root.join("readonly"), &package, false)?;
        private_dir(&root.join("allowed"), &package, true)?;
        Ok(profile)
    }
}

// A custom SID confers no Windows capability such as internetClient. Only
// the ACLs created below recognize this per-profile name.
struct Cap(*mut PSID, u32);
impl Drop for Cap {
    fn drop(&mut self) {
        unsafe {
            for i in 0..self.1 {
                LocalFree(*self.0.add(i as usize));
            }
            LocalFree(self.0.cast());
        }
    }
}
fn capability(key: &str) -> Result<Cap> {
    ensure!(
        key.len() == 64 && key.bytes().all(|x| x.is_ascii_hexdigit()),
        "invalid profile key"
    );
    named_capability(&format!("ZombieGuard.Files.{key}"))
}

fn named_capability(name: &str) -> Result<Cap> {
    let mut groups = Cap(null_mut(), 0);
    let mut sid = Cap(null_mut(), 0);
    let name = wide(name);
    unsafe {
        check(DeriveCapabilitySidsFromName(
            name.as_ptr(),
            &mut groups.0,
            &mut groups.1,
            &mut sid.0,
            &mut sid.1,
        ))?;
    }
    ensure!(sid.1 == 1, "invalid capability SID count");
    Ok(sid)
}
pub(super) fn profile_dir(path: &Path, key: &str, writable: bool) -> Result<()> {
    let sid = capability(key)?;
    private_dir(path, &sid_text(unsafe { *sid.0 })?, writable)
}

pub(super) fn has_write_grant(path: &Path, key: &str) -> Result<bool> {
    let id = capability(key)?;
    let file = wide(path.to_str().context("profile path")?);
    let mut sd = null_mut();
    let mut acl = null_mut();
    // SAFETY: GetNamedSecurityInfo returns a self-contained descriptor. The ACL
    // is borrowed only until LocalFree and Windows validates each ACE.
    unsafe {
        let err = GetNamedSecurityInfoW(
            file.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut acl,
            null_mut(),
            &mut sd,
        );
        ensure!(err == 0, "cannot inspect profile permissions: {err}");
        let mut found = false;
        if !acl.is_null() {
            for i in 0..(*acl).AceCount {
                let mut ace = null_mut();
                if GetAce(acl, i.into(), &mut ace) != 0 && (*ace.cast::<ACE_HEADER>()).AceType == 0
                {
                    let entry = ace.cast::<ACCESS_ALLOWED_ACE>();
                    if (*entry).Mask & 0x1301bf == 0x1301bf
                        && EqualSid(std::ptr::addr_of_mut!((*entry).SidStart).cast(), *id.0) != 0
                    {
                        found = true;
                        break;
                    }
                }
            }
        }
        LocalFree(sd);
        Ok(found)
    }
}

fn private_dir(path: &Path, package: &str, writable: bool) -> Result<()> {
    std::fs::create_dir(path)?;
    let (rights, label) = if writable {
        ("0x1301bf", "S:(ML;OICI;NW;;;LW)")
    } else {
        ("0x1200a9", "")
    };
    let owner = user_sid()?;
    // Owner Rights removes implicit WRITE_DAC for the lowbox owner.
    let acl = wide(&format!(
        "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;{owner})(A;OICI;RC;;;OW)(A;OICI;{rights};;;{package}){label}"
    ));
    let file = wide(path.to_str().context("scratch path")?);
    let mut sd = null_mut();
    let flags = DACL_SECURITY_INFORMATION
        | PROTECTED_DACL_SECURITY_INFORMATION
        | if label.is_empty() {
            0
        } else {
            LABEL_SECURITY_INFORMATION
        };
    unsafe {
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            SDDL_REVISION,
            &mut sd,
            null_mut(),
        ))?;
        let result = check(SetFileSecurityW(file.as_ptr(), flags, sd));
        LocalFree(sd);
        result.context("setting private AppContainer directory permissions")?;
    }

    Ok(())
}

struct Attributes(Vec<usize>);
impl Attributes {
    fn new(count: u32) -> Result<Self> {
        let mut size = 0;
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size);
            ensure!(size > 0, "invalid attribute size");
            let mut buf = vec![0usize; size.div_ceil(size_of::<usize>())];
            check(InitializeProcThreadAttributeList(
                buf.as_mut_ptr().cast(),
                count,
                0,
                &mut size,
            ))
            .context("InitializeProcThreadAttributeList")?;
            Ok(Self(buf))
        }
    }
    fn add<T>(&mut self, key: u32, value: &T) -> Result<()> {
        // All attribute values live in spawn's stack frame until CreateProcess returns.
        unsafe {
            check(UpdateProcThreadAttribute(
                self.0.as_mut_ptr().cast(),
                0,
                key as usize,
                std::ptr::from_ref(value).cast(),
                size_of_val(value),
                null_mut(),
                null(),
            ))
            .with_context(|| format!("UpdateProcThreadAttribute({key:#x})"))?;
        }
        Ok(())
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe {
            DeleteProcThreadAttributeList(self.0.as_mut_ptr().cast());
        }
    }
}

fn job() -> Result<OwnedHandle> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
            | JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
            | JOB_OBJECT_UILIMIT_HANDLES
            | JOB_OBJECT_UILIMIT_GLOBALATOMS,
    };
    unsafe {
        let handle = CreateJobObjectW(null(), null());
        check((!handle.is_null()) as i32)?;
        let owned = OwnedHandle::from_raw_handle(handle);
        check(SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            size_of_val(&limits) as u32,
        ))
        .context("JobProcessLimits")?;
        check(SetInformationJobObject(
            handle,
            JobObjectBasicUIRestrictions,
            std::ptr::from_ref(&ui).cast(),
            size_of_val(&ui) as u32,
        ))
        .context("JobUIRestrictions")?;
        Ok(owned)
    }
}

pub struct Child {
    job: OwnedHandle,
    process: OwnedHandle,
    pub(super) input: Option<io::PipeWriter>,
    pub(super) output: Option<io::PipeReader>,
    pub(super) errors: Option<io::PipeReader>,
    deadline: Option<Instant>,
}

pub(super) fn spawn(req: ContainerRequest) -> Result<Child> {
    use mxc_sdk::v1::policy::{ClipboardPolicy, NetworkAction};
    let network = req.network.as_ref().context("missing network policy")?;
    let out = network.egress.as_ref().context("missing egress")?;
    let incoming = network.ingress.as_ref().context("missing ingress")?;
    ensure!(
        out.default == Some(NetworkAction::Deny)
            && out.allow.is_none()
            && incoming.default == Some(NetworkAction::Deny)
            && incoming.host_loopback == Some(NetworkAction::Deny)
            && req.inherit_default_environment == Some(false),
        "Windows requires an offline policy"
    );
    let ui = req.ui.context("missing UI policy")?;
    ensure!(
        ui.clipboard == ClipboardPolicy::None && !ui.allow_input_injection,
        "unsupported desktop access"
    );
    let mut env = req.environment.context("missing private environment")?;
    let home = env
        .iter()
        .find(|(key, _)| key == "HOME")
        .context("missing HOME")?;
    let home = Path::new(&home.1).canonicalize()?;
    let id = name(&home)?;
    let exe = req
        .command
        .strip_prefix('"')
        .and_then(|s| s.split_once('"'))
        .context("unquoted executable")?
        .0;
    let readonly = home.with_file_name("readonly");
    let cap = env
        .iter()
        .find(|(k, _)| k == "SZB_PROFILE_CAP")
        .map(|(_, key)| capability(key))
        .transpose()?;
    let registry = named_capability("registryRead")?;
    let jvm = env.iter().any(|(k, v)| k == "SZB_JVM" && v == "1");
    if jvm {
        let path = Path::new(exe);
        ensure!(
            !ui.disable
                && (path.ends_with("java.exe")
                    || path.canonicalize()? == readonly.join("szb-probe.exe")),
            "invalid JVM capability target"
        );
    }
    let fs = req.filesystem.context("missing file policy")?;
    let permitted = |file: &Path| -> Result<bool> {
        let canonical = file.canonicalize()?;
        if canonical.starts_with(&readonly) {
            return Ok(true);
        }
        if cap.is_some() {
            for path in &fs.readonly_paths {
                if canonical.starts_with(Path::new(path).canonicalize()?) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    };
    ensure!(permitted(Path::new(exe))?, "executable outside staging");
    let cwd = req.working_directory.context("missing working directory")?;
    let dir = Path::new(&cwd).canonicalize()?;
    ensure!(
        dir == home || permitted(&dir)?,
        "working directory outside staging"
    );
    let cwd = wide(&cwd);
    let exe = wide(exe);
    let mut command = wide(&req.command);
    env.sort_by_key(|(k, _)| k.to_ascii_uppercase());
    let mut block = Vec::new();
    for (key, value) in env {
        ensure!(
            !key.contains(['=', '\0']) && !value.contains('\0'),
            "invalid environment"
        );
        block.extend(wide(&format!("{key}={value}")));
    }
    block.push(0);
    let job = job().context("JobObject")?;
    let (stdin, input) = io::pipe().context("CreatePipe")?;
    let (output, stdout) = io::pipe().context("CreatePipe")?;
    let (errors, stderr) = io::pipe().context("CreatePipe")?;
    let handles = [
        stdin.as_raw_handle(),
        stdout.as_raw_handle(),
        stderr.as_raw_handle(),
    ];
    let mut sid = null_mut();
    let headless = ui.disable;
    // SAFETY: all borrowed handles, attribute values, UTF-16 buffers and SIDs
    // outlive CreateProcess. Only the three child pipe ends are inherited.
    unsafe {
        let hr = DeriveAppContainerSidFromAppContainerName(id.as_ptr(), &mut sid);
        ensure!(hr == 0, "derive AppContainer SID: {hr:#x}");
        let sid = Sid(sid);
        let mut caps = SECURITY_CAPABILITIES {
            AppContainerSid: sid.0,
            ..Default::default()
        };
        let mut grants: Vec<_> = cap
            .iter()
            .chain(jvm.then_some(&registry))
            .map(|sid| SID_AND_ATTRIBUTES {
                Sid: *sid.0,
                Attributes: 4,
            }) // SE_GROUP_ENABLED
            .collect();
        if !grants.is_empty() {
            caps.Capabilities = grants.as_mut_ptr();
            caps.CapabilityCount = grants.len() as u32;
        }
        let jobs = [job.as_raw_handle()];
        let lpac = PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT;
        let restrict = PROCESS_CREATION_CHILD_PROCESS_RESTRICTED;
        let no_win32k = 1u64 << 28;
        let mut attrs = Attributes::new(4 + u32::from(!jvm) + u32::from(headless))?;
        for h in handles {
            check(SetHandleInformation(
                h,
                HANDLE_FLAG_INHERIT,
                HANDLE_FLAG_INHERIT,
            ))
            .context("SetHandleInformation")?;
        }
        attrs.add(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles)?;
        attrs.add(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;
        attrs.add(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, &caps)?;
        // Windows GPU drivers need the standard package grants for WGL.
        if !jvm {
            attrs.add(PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY, &lpac)?;
        }
        attrs.add(PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, &restrict)?;
        if headless {
            attrs.add(PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &no_win32k)?;
        }
        let mut si = STARTUPINFOEXW::default();
        si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        si.StartupInfo.hStdInput = handles[0];
        si.StartupInfo.hStdOutput = handles[1];
        si.StartupInfo.hStdError = handles[2];
        si.lpAttributeList = attrs.0.as_mut_ptr().cast();
        let mut pi = PROCESS_INFORMATION::default();
        check(CreateProcessW(
            exe.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            1,
            CREATE_UNICODE_ENVIRONMENT
                | CREATE_SUSPENDED
                // A hidden console can still require conhost during DLL
                // initialization. The single-process job uses only pipes.
                | DETACHED_PROCESS
                | EXTENDED_STARTUPINFO_PRESENT,
            block.as_ptr().cast(),
            cwd.as_ptr(),
            &si.StartupInfo,
            &mut pi,
        ))
        .context("CreateProcessW")?;
        let thread = OwnedHandle::from_raw_handle(pi.hThread);
        let process = OwnedHandle::from_raw_handle(pi.hProcess);
        verify_container(pi.hProcess, &sid_text(sid.0)?, &registry, jvm)
            .context("AppContainer token")?;
        let previous = ResumeThread(thread.as_raw_handle());
        check((previous != u32::MAX) as i32).context("ResumeThread")?;
        ensure!(previous == 1, "unexpected suspend count");
        Ok(Child {
            job,
            process,
            input: Some(input),
            output: Some(output),
            errors: Some(errors),
            deadline: req
                .timeout_ms
                .map(|ms| Instant::now() + Duration::from_millis(ms.into())),
        })
    }
}

impl Child {
    pub fn warnings(&self) -> Vec<String> {
        vec![]
    }
    pub fn take_stdout(&mut self) -> Option<io::PipeReader> {
        self.output.take()
    }
    pub fn take_stderr(&mut self) -> Option<io::PipeReader> {
        self.errors.take()
    }
    pub fn take_stdin(&mut self) -> Option<io::PipeWriter> {
        self.input.take()
    }
    pub fn kill(&mut self) -> io::Result<()> {
        unsafe { check(TerminateJobObject(self.job.as_raw_handle(), 1)) }
    }
    pub fn try_wait(&self) -> io::Result<Option<i32>> {
        unsafe {
            match WaitForSingleObject(self.process.as_raw_handle(), 0) {
                WAIT_TIMEOUT => Ok(None),
                WAIT_OBJECT_0 => {
                    let mut code = 0;
                    check(GetExitCodeProcess(self.process.as_raw_handle(), &mut code))?;
                    Ok(Some(code as i32))
                }
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
    pub fn wait(&mut self) -> io::Result<WaitResult> {
        self.input.take();
        for mut stream in [self.output.take(), self.errors.take()]
            .into_iter()
            .flatten()
        {
            std::thread::spawn(move || {
                let _ = io::copy(&mut stream, &mut io::sink());
            });
        }
        loop {
            if let Some(code) = self.try_wait()? {
                return Ok(WaitResult::Exited(code));
            }
            if self.deadline.is_some_and(|d| Instant::now() >= d) {
                self.kill()?;
                unsafe {
                    check(
                        (WaitForSingleObject(self.process.as_raw_handle(), 5000) == WAIT_OBJECT_0)
                            as i32,
                    )?;
                }
                return Ok(WaitResult::TimedOut);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_capabilities_are_distinct_and_inherited() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let parent = tmp.path().join("parent");
        let child = parent.join("child");
        let key = "a".repeat(64);
        profile_dir(&parent, &key, true)?;
        std::fs::create_dir(&child)?;
        assert!(has_write_grant(&child, &key)?);
        assert!(!has_write_grant(&child, &"b".repeat(64))?);
        assert!(profile_dir(&child, &key, false).is_err());
        Ok(())
    }
}
