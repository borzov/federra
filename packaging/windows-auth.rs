#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn verify() -> windows::core::Result<bool> {
    use windows::{
        Security::Credentials::UI::{UserConsentVerificationResult, UserConsentVerifier},
        Win32::{
            System::WinRT::{IUserConsentVerifierInterop, RO_INIT_MULTITHREADED, RoInitialize},
            UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
        },
        core::{HSTRING, factory},
    };
    let mut args = std::env::args().skip(1);
    let Some(reason) = args.next() else {
        return Ok(false);
    };
    let expected = args.next().and_then(|s| s.parse::<u32>().ok());
    // A single-use Windows process owns this WinRT apartment until it exits.
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let interop = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
    let mut pid = 0;
    // The OS owns the borrowed window. Never attach a prompt to another app.
    let window = unsafe { GetForegroundWindow() };
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
    }
    if pid == 0 || Some(pid) != expected {
        return Ok(false);
    }
    let request: windows_future::IAsyncOperation<UserConsentVerificationResult> =
        unsafe { interop.RequestVerificationForWindowAsync(window, &HSTRING::from(reason))? };
    Ok(request.join()? == UserConsentVerificationResult::Verified)
}

fn main() {
    #[cfg(windows)]
    if matches!(verify(), Ok(true)) {
        return;
    }
    std::process::exit(1)
}
