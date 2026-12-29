//! Bridge to Kotlin (com.hdmitodata.receiver.Native).
#![allow(unsafe_op_in_unsafe_fn)]
use crate::engine::Engine;
use hdmi_data_core::session::Session;
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jint, jlong, jstring};
use jni::JNIEnv;
use std::{io::Write, os::fd::FromRawFd, sync::atomic::Ordering::Relaxed};

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_hdmitodata_receiver_Native_start(mut env: JNIEnv, _: JClass, fd: jint, desc: JByteArray, workers: jint, dir: JString) -> jlong {
    let dir = env.get_string(&dir).map(|s| String::from(s)).unwrap_or_default();
    let r = env.convert_byte_array(&desc).map_err(|e| e.to_string()).and_then(|d| Engine::start(fd, &d, workers as usize, dir.into()));
    match r {
        Ok(e) => Box::into_raw(Box::new(e)) as jlong,
        Err(e) => {
            let _ = env.throw_new("java/io/IOException", e);
            0
        }
    }
}

/// # Safety: h comes from start and has not been stopped.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_hdmitodata_receiver_Native_stop(_: JNIEnv, _: JClass, h: jlong) {
    drop(Box::from_raw(h as *mut Engine));
}

/// Status as key=value lines.
/// # Safety: h comes from start and has not been stopped.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_hdmitodata_receiver_Native_status(env: JNIEnv, _: JClass, h: jlong) -> jstring {
    let s = &(*(h as *const Engine)).shared;
    let usb = s.usb_error.lock().unwrap().clone().unwrap_or_default();
    let (st, ss) = (&s.stats, s.session.lock().unwrap());
    let ms = ss.took.or(ss.started.map(|t| t.elapsed())).map_or(0, |d| d.as_millis());
    let (name, size, sha) = ss.meta.as_ref().map_or(Default::default(), |m| {
        (m.name.replace(['\n', '\r'], " "), m.size, m.sha.iter().map(|b| format!("{b:02x}")).collect::<String>())
    });
    let t = format!(
        "usb={usb}\ncaptured={}\nvalid={}\ndropped={}\naltered={}\nname={name}\nsize={size}\nsha={sha}\nreceived={}\nneeded={}\ngood={}\nbad={}\nms={ms}\ndone={}\nready={}\nerror={}",
        st.captured.load(Relaxed), st.valid.load(Relaxed), st.dropped.load(Relaxed), st.altered.load(Relaxed), ss.received(), ss.needed(), ss.good, ss.bad,
        ss.finished(), ss.data.is_some(), ss.error.as_deref().unwrap_or(""));
    drop(ss);
    let t = t + "\n" + &s.claude.status();
    env.new_string(t).map_or(std::ptr::null_mut(), |s| s.into_raw())
}

/// Writes the received file to fd (takes ownership of it), then frees the memory.
/// # Safety: h comes from start and has not been stopped; fd was detached by Kotlin.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_hdmitodata_receiver_Native_save(_: JNIEnv, _: JClass, h: jlong, fd: jint) -> jboolean {
    let mut f = std::fs::File::from_raw_fd(fd);
    let e = &*(h as *const Engine);
    let data = e.shared.session.lock().unwrap().data.take();
    let Some(d) = data else { return 0 };
    let ok = f.write_all(&d).and_then(|_| f.sync_all()).is_ok();
    if !ok {
        e.shared.session.lock().unwrap().data = Some(d);
    }
    ok as jboolean
}

/// Forgets the current file so it can be received again from the start.
/// # Safety: h comes from start and has not been stopped.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_hdmitodata_receiver_Native_reset(_: JNIEnv, _: JClass, h: jlong) {
    let e = &*(h as *const Engine);
    *e.shared.session.lock().unwrap() = Session::new();
}

/// Network Claude may use. An empty string = not allowed.
/// # Safety: h comes from start and has not been stopped.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_hdmitodata_receiver_Native_claudeNetwork(mut env: JNIEnv, _: JClass, h: jlong, name: JString) {
    let name = env.get_string(&name).map(|s| String::from(s)).unwrap_or_default();
    let e = &*(h as *const Engine);
    e.shared.claude.set_network(Some(name).filter(|n| !n.is_empty()));
}

/// # Safety: h comes from start and has not been stopped.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_hdmitodata_receiver_Native_claudeConfirm(_: JNIEnv, _: JClass, h: jlong, same: jboolean) {
    let e = &*(h as *const Engine);
    e.shared.claude.confirm(same != 0);
}

/// # Safety: h comes from start and has not been stopped.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_hdmitodata_receiver_Native_claudeForget(_: JNIEnv, _: JClass, h: jlong) {
    let e = &*(h as *const Engine);
    e.shared.claude.forget();
}
