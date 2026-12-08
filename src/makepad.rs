//! The implementation for Makepad, which keeps its Android state in [makepad-android-state].
//!
//! [makepad-android-state]: https://docs.rs/makepad-android-state/latest/makepad_android_state/

use makepad_android_state as makepad;
use crate::{
    Error, IntentComponents, IntentSource, JavaVM, JNIEnv, JObject,
    JobHandle, KeepAliveHandle, RawIntent, RawJob,
};

pub fn with_activity_inner<F, R>(f: F) -> crate::Result<R>
where
    F: for<'a, 'b, 'c, 'd> FnOnce(&'a mut JNIEnv<'b>, &'c JObject<'d>) -> R,
{
    with_context(makepad::get_activity().cast(), "activity", f)
}

pub fn with_application_context_inner<F, R>(f: F) -> crate::Result<R>
where
    F: for<'a, 'b, 'c, 'd> FnOnce(&'a mut JNIEnv<'b>, &'c JObject<'d>) -> R,
{
    let application_context = makepad::get_application_context();
    if application_context.is_null() {
        // An older makepad-platform never sets it, so we get it from the current activity.
        return with_context(makepad::get_activity().cast(), "application context", |env, activity| {
            crate::with_application_context_of(env, activity, f)
        })?;
    }
    with_context(application_context.cast(), "application context", f)
}

pub fn intent_components() -> Option<IntentComponents> {
    Some(IntentComponents {
        receiver: makepad::INTENT_RECEIVER_CLASS,
        activity: makepad::INTENT_ACTIVITY_CLASS,
        job_service: makepad::JOB_SERVICE_CLASS,
    })
}

pub fn register_intent_handler(
    action: &'static str,
    handler: impl Fn(RawIntent) + Send + Sync + 'static,
) -> bool {
    makepad::register_intent_handler(action, move |raw| {
        let makepad::RawIntent { env, intent, source, keep_alive } = raw;
        let source = match source {
            makepad::IntentSource::Receiver => IntentSource::Receiver,
            makepad::IntentSource::Activity => IntentSource::Activity,
            // A newer makepad-android-state's source, which our `IntentSource` has no variant for.
            _ => return,
        };
        handler(RawIntent {
            env: env.cast(),
            intent: intent.cast(),
            source,
            keep_alive: keep_alive.map(|keep_alive| {
                Box::new(KeepAlive(keep_alive)) as Box<dyn KeepAliveHandle>
            }),
        });
    })
}

pub fn register_job_handler(job_id: i32, handler: impl Fn(RawJob) + Send + Sync + 'static) -> bool {
    makepad::register_job_handler(job_id, move |raw| handler(RawJob {
        job_id: raw.job_id,
        is_expedited: raw.is_expedited,
        handle: Box::new(Job(raw.handle)),
    }))
}

/// Runs `f` with the JNI env and `context`, a global ref, or errors with `null_error` if it's null.
fn with_context<F, R>(context: crate::sys::jobject, null_error: &'static str, f: F) -> crate::Result<R>
where
    F: for<'a, 'b, 'c, 'd> FnOnce(&'a mut JNIEnv<'b>, &'c JObject<'d>) -> R,
{
    if context.is_null() {
        return Err(Error::NullPtr(null_error));
    }
    let jvm = unsafe { JavaVM::from_raw(makepad::get_java_vm().cast()) }?;
    let mut env = jvm.attach_current_thread_permanently()?;
    let context = unsafe { JObject::from_raw(context) };
    Ok(f(&mut env, &context))
}

struct KeepAlive(Box<dyn makepad::KeepAliveHandle>);

impl KeepAliveHandle for KeepAlive {
    fn on_expiring(&self, f: Box<dyn FnOnce() + Send>) {
        self.0.on_expiring(f);
    }
}

struct Job(Box<dyn makepad::JobHandle>);

impl JobHandle for Job {
    fn on_stopping(&self, f: Box<dyn FnOnce() + Send>) {
        self.0.on_stopping(f);
    }

    fn finish(self: Box<Self>, retry: bool) {
        self.0.finish(retry);
    }
}
