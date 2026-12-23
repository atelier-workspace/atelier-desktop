//! Asks the system whether the person at the computer is its user (Touch
//! ID, or the session's password), before showing the recovery phrase
//! (ADR 0110 §10).
//!
//! Only macOS offers it to the app for now: elsewhere, the phrase isn't
//! shown again.

use gpui::{App, Task};

/// Whether this system can ask.
pub const IS_AVAILABLE: bool = cfg!(target_os = "macos");

/// Asks for the person; `reason` ends the system's sentence ("Atelier is
/// trying to…"). The task gives whether they were recognised: `false` too if
/// they cancelled or the system can't ask.
#[cfg(target_os = "macos")]
pub fn ask(reason: &str, cx: &App) -> Task<bool> {
    use std::sync::mpsc;

    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::{NSError, NSString};

    // Only links the framework: its one class is found by its name.
    #[link(name = "LocalAuthentication", kind = "framework")]
    unsafe extern "C" {}

    /// `LAPolicyDeviceOwnerAuthentication`: Touch ID, a watch or the password.
    const DEVICE_OWNER: isize = 2;

    let Some(class) = AnyClass::get(c"LAContext") else {
        return Task::ready(false);
    };
    let (answer, answered) = mpsc::channel();
    // SAFETY: `new` returns an object owned by the caller, for any class.
    let context: Retained<AnyObject> = unsafe { msg_send![class, new] };
    let reply = RcBlock::new(move |recognised: Bool, _error: *mut NSError| {
        // Nobody listens any more if the window closed meanwhile.
        let _ = answer.send(recognised.as_bool());
    });
    // SAFETY: the types are those of `evaluatePolicy:localizedReason:reply:`,
    // which copies the block. macOS calls it on a thread of its own: it only
    // holds a `Sender`, which can go there.
    let () = unsafe {
        msg_send![
            &*context,
            evaluatePolicy: DEVICE_OWNER,
            localizedReason: &*NSString::from_str(reason),
            reply: &*reply
        ]
    };
    let waiting = cx
        .background_executor()
        .spawn(async move { answered.recv().unwrap_or(false) });
    cx.spawn(async move |_| {
        let recognised = waiting.await;
        // Released only now: without its context, the question is withdrawn.
        drop(context);
        recognised
    })
}

/// Nothing to ask with.
#[cfg(not(target_os = "macos"))]
pub fn ask(_reason: &str, _cx: &App) -> Task<bool> {
    Task::ready(false)
}
