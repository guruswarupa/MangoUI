//! The part of libpolkit-agent-1 used here: a `PolkitAgentSession` hands the password to polkit's own helper, which
//! checks it and tells polkit. This program never checks a password itself.

use std::ffi::{CString, c_char, c_int, c_void};

use gtk4::glib::{self, gobject_ffi::GObject, prelude::*, translate::from_glib_full};

unsafe extern "C" {
    fn polkit_unix_user_new(uid: c_int) -> *mut GObject;
    fn polkit_agent_session_new(identity: *mut GObject, cookie: *const c_char) -> *mut GObject;
    fn polkit_agent_session_initiate(session: *mut c_void);
    fn polkit_agent_session_response(session: *mut c_void, response: *const c_char);
    fn polkit_agent_session_cancel(session: *mut c_void);
}

/// One try at a password. It emits `request`, `show-info`, `show-error` and `completed`.
#[derive(Clone)]
pub struct Session(pub glib::Object);

impl Session {
    pub fn new(uid: u32, cookie: &str) -> Option<Session> {
        let cookie = CString::new(cookie).ok()?;
        // SAFETY: both calls return a new reference that is ours; the identity is released when `identity` is dropped.
        unsafe {
            let identity = polkit_unix_user_new(uid as c_int);
            if identity.is_null() {
                return None;
            }
            let identity: glib::Object = from_glib_full(identity);
            let session = polkit_agent_session_new(identity.as_ptr(), cookie.as_ptr());
            (!session.is_null()).then(|| Session(from_glib_full(session)))
        }
    }

    fn raw(&self) -> *mut c_void {
        self.0.as_ptr().cast()
    }

    pub fn initiate(&self) {
        // SAFETY: the object is a PolkitAgentSession and alive.
        unsafe { polkit_agent_session_initiate(self.raw()) }
    }

    pub fn respond(&self, password: &str) {
        if let Ok(p) = CString::new(password) {
            // SAFETY: as above; the string is valid for the call.
            unsafe { polkit_agent_session_response(self.raw(), p.as_ptr()) }
        }
    }

    pub fn cancel(&self) {
        // SAFETY: as above.
        unsafe { polkit_agent_session_cancel(self.raw()) }
    }
}
