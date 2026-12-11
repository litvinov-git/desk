//! Checks the user's password with PAM.

use std::ffi::{CStr, CString, c_char, c_int, c_void};

use zeroize::Zeroize;

/// The system's ordinary password rules, so nothing has to be installed.
const SERVICE: &CStr = c"system-auth";

const SUCCESS: c_int = 0;
const CONVERSATION_ERROR: c_int = 19;
const PROMPT_HIDDEN: c_int = 1;
const ERROR_MESSAGE: c_int = 3;
const INFO_MESSAGE: c_int = 4;

#[repr(C)]
struct Message {
    style: c_int,
    text: *const c_char,
}

#[repr(C)]
struct Response {
    text: *mut c_char,
    code: c_int,
}

type Converse =
    unsafe extern "C" fn(c_int, *mut *const Message, *mut *mut Response, *mut c_void) -> c_int;

#[repr(C)]
struct Conversation {
    converse: Converse,
    data: *mut c_void,
}

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(
        service: *const c_char,
        user: *const c_char,
        conversation: *const Conversation,
        handle: *mut *mut c_void,
    ) -> c_int;
    fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
}

struct Answers {
    password: CString,
    /// What PAM wants the user told, such as that the account is locked.
    messages: Vec<String>,
}

/// Answers PAM's questions with the password.
unsafe extern "C" fn converse(
    count: c_int,
    messages: *mut *const Message,
    responses: *mut *mut Response,
    data: *mut c_void,
) -> c_int {
    let Ok(count) = usize::try_from(count) else {
        return CONVERSATION_ERROR;
    };
    // Safety: `data` is the `Answers` given to `pam_start`, and PAM passes
    // `count` messages. PAM frees the responses and their strings with `free`.
    unsafe {
        let answers = &mut *data.cast::<Answers>();
        let replies = libc::calloc(count, size_of::<Response>()).cast::<Response>();
        if replies.is_null() {
            return CONVERSATION_ERROR;
        }
        for i in 0..count {
            let message = &**messages.add(i);
            match message.style {
                PROMPT_HIDDEN => {
                    (*replies.add(i)).text = libc::strdup(answers.password.as_ptr());
                }
                ERROR_MESSAGE | INFO_MESSAGE if !message.text.is_null() => {
                    let text = CStr::from_ptr(message.text).to_string_lossy();
                    answers.messages.push(text.into_owned());
                }
                _ => {}
            }
        }
        *responses = replies;
    }
    SUCCESS
}

fn user_name() -> Option<CString> {
    // Safety: the entry is copied before anything else can overwrite it.
    unsafe {
        let entry = libc::getpwuid(libc::getuid());
        (!entry.is_null()).then(|| CStr::from_ptr((*entry).pw_name).to_owned())
    }
}

/// Blocks, for seconds when the password is wrong. The error is for the user.
pub fn check(password: &str) -> Result<(), String> {
    let user = user_name().ok_or("unknown user")?;
    // With room for the final zero, so that no unwiped copy is left behind.
    let mut bytes = Vec::with_capacity(password.len() + 1);
    bytes.extend_from_slice(password.as_bytes());
    let password = CString::new(bytes).map_err(|_| "wrong password")?;
    let mut answers = Answers {
        password,
        messages: Vec::new(),
    };
    let conversation = Conversation {
        converse,
        data: (&raw mut answers).cast(),
    };
    let mut handle = std::ptr::null_mut();
    // Safety: everything passed outlives the transaction, which ends here.
    let status = unsafe {
        let mut status = pam_start(SERVICE.as_ptr(), user.as_ptr(), &conversation, &mut handle);
        if status == SUCCESS {
            status = pam_authenticate(handle, 0);
        }
        pam_end(handle, status);
        status
    };
    std::mem::take(&mut answers.password)
        .into_bytes_with_nul()
        .zeroize();

    if status == SUCCESS {
        Ok(())
    } else if answers.messages.is_empty() {
        Err("wrong password".into())
    } else {
        Err(answers.messages.join("\n"))
    }
}
