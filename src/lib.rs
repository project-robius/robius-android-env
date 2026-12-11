//! Abstractions for Rust access to Android state (native Java objects)
//! managed by UI toolkits.
//!
//! # Usage of this crate
//! This crate exists for two kinds of downstream users:
//! 1. The UI toolkit that exposes its key internal states that hold
//!    the current Android activity being displayed and the Java VM / JNI environment.
//!    Either the UI toolkit or the app itself should set these states on startup,
//!    either by using [ndk-context] or by activating a feature for a specific UI toolkit.
//! 2. The platform feature "middleware" crates that need to access the current activity
//!    and JNI environment from Rust code in order to interact with the Android platform.
//!
//! ## What middleware crates get
//! * [`with_activity()`]: the JNI env and the current Activity,
//!   which some apps must provide using [`set_activity()`].
//! * [`with_application_context()`]: the JNI env and the app's Application context,
//!   which on Makepad also works with no Activity, e.g. in a process started for a broadcast.
//! * [`get_toolkit_components()`], [`register_intent_handler()`] and [`register_job_handler()`]:
//!   the UI toolkit's Android components that hand intents and jobs to Rust, if it ships any.
//!
//! ## Supported UI toolkits
//! * [Makepad]: enable the `makepad` Cargo feature.
//! * UI toolkits compatible with [ndk-context]: supported by default,
//!   but apps that use [android-activity] must call [`set_activity()`] (see below).
//! * Others coming soon! (in the meantime, see below)
//!
//! ## Usage of this crate for other UI toolkits
//! For any other UI toolkits that support [ndk-context], you don't need to enable any cargo features.
//! However, either your application code or the UI toolkit must manually initialize the Android context
//! owned by [ndk-context], i.e., by invoking [`initialize_android_context()`](https://docs.rs/ndk-context/latest/ndk_context/fn.initialize_android_context.html).
//! Some UI toolkits automatically do this for you, typically via the [ndk-glue] crate.
//! While it isn't set, ndk-context panics when asked for it; this crate catches that
//! and returns an error instead, unless your app sets `panic = "abort"`.
//!
//! [android-activity] 0.6.1 and later only give [ndk-context] the Application, not the Activity.
//! If your app uses it (e.g., through winit, egui, or Bevy), call [`set_activity()`] in `android_main`,
//! or else [`with_activity()`] returns an error.
//!
//! [Makepad]: https://github.com/makepad/makepad/
//! [android-activity]: https://docs.rs/android-activity/latest/android_activity/
//! [ndk-context]: https://docs.rs/ndk-context/latest/ndk_context/
//! [ndk-glue]: https://crates.io/crates/ndk-glue

#[cfg_attr(feature = "makepad", path = "makepad.rs")]
#[cfg_attr(not(feature = "makepad"), path = "ndk_context.rs")]
mod inner;

#[cfg(all(not(feature = "makepad"), not(feature = "ndk-context")))]
compile_error!("Must enable either 'makepad' or 'ndk-context' feature");

// Re-export all types that downstream users might need to instantiate.
pub use jni::{JavaVM, JNIEnv, objects::JObject, errors::{Result, Error, JniError}};

/// Re-exports of low-level pointer types from the `jni-sys` crate.
pub mod sys {
    pub use jni::sys::{jobject, JNIEnv};
}

/// Runs `f` with the JNI env and the current Activity.
///
/// Errors with `Error::NullPtr("activity")` if there's none, e.g. in a process started for a broadcast
/// or if the app needs to call [`set_activity()`] first,
/// or with `Error::JavaException`, leaving it pending, if this thread already has one.
pub fn with_activity<F, R>(f: F) -> Result<R>
where
    F: for<'a, 'b, 'c, 'd> FnOnce(&'a mut JNIEnv<'b>, &'c JObject<'d>) -> R,
{
    inner::with_activity_inner(f)
}

/// Sets the Activity that [`with_activity()`] uses, for toolkits that only give ndk-context a Context.
///
/// `android-activity` 0.6.1 and later give ndk-context the Application instead of the Activity,
/// so an app that uses it (e.g., through winit, egui, or Bevy) must call this in `android_main`:
///
/// ```ignore
/// #[unsafe(no_mangle)]
/// fn android_main(app: android_activity::AndroidApp) {
///     // SAFETY: `app` keeps this reference to its Activity valid.
///     unsafe { robius_android_env::set_activity(app.activity_as_ptr()) }.unwrap();
///     // ...
/// }
/// ```
///
/// When Android recreates the Activity, e.g., after a rotation, `android_main` runs again
/// and sets the new one. We only keep a weak reference, so the old one can still be freed.
///
/// On Makepad, this does nothing, as it keeps track of its own Activity.
///
/// # Safety
/// `activity` must be a valid JNI reference for the duration of this call.
pub unsafe fn set_activity(activity: *mut std::ffi::c_void) -> Result<()> {
    unsafe { inner::set_activity_inner(activity) }
}

/// Runs `f` with the JNI env and the app's Application context, which on Makepad needs no Activity.
///
/// On ndk-context hosts we get it from the host's context, so it errors while that isn't set.
/// Like [`with_activity()`], it errors with `Error::JavaException` if this thread already has one.
pub fn with_application_context<F, R>(f: F) -> Result<R>
where
    F: for<'a, 'b, 'c, 'd> FnOnce(&'a mut JNIEnv<'b>, &'c JObject<'d>) -> R,
{
    inner::with_application_context_inner(f)
}

/// The UI toolkit's manifest components that hand intents and jobs to Rust, as Java class names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolkitComponents {
    /// A non-exported `BroadcastReceiver`, which Android starts the process for.
    pub receiver: &'static str,
    /// A non-exported, invisible `Activity` that hands its intent over and finishes.
    pub activity: &'static str,
    /// A `JobService` that hands each job to the handler registered for its id.
    pub job_service: &'static str,
}

/// Returns the toolkit's components, or `None` if it ships none, as on ndk-context hosts.
///
/// The app's manifest has to declare a component before anything can target it, so check that first.
pub fn get_toolkit_components() -> Option<ToolkitComponents> {
    inner::get_toolkit_components()
}

/// An intent a toolkit component received.
///
/// `env` and `intent` are only valid during the handler call.
pub struct RawIntent {
    pub env: *mut sys::JNIEnv,
    pub intent: sys::jobject,
    /// `Some` for receiver deliveries, and keeps the process running until it's dropped.
    pub keep_alive: Option<Box<dyn KeepAliveHandle>>,
}

/// Keeps the process running while it's held.
pub trait KeepAliveHandle: Send + Sync + 'static {
    /// Runs `f` once if the OS takes the process's running time back before the handle drops:
    /// on the main thread, or right away on this thread if that already happened.
    fn on_expiring(&self, f: Box<dyn FnOnce() + Send>);
}

/// A job the toolkit's job service started for a registered job id.
pub struct RawJob {
    pub handle: Box<dyn JobHandle>,
}

/// A running job; dropping it without calling `finish` asks for another run.
pub trait JobHandle: Send + Sync + 'static {
    /// Runs `f` once if the OS stops the job early (a time limit, or a lost constraint):
    /// on the main thread, or right away on this thread if that already happened.
    fn on_stopping(&self, f: Box<dyn FnOnce() + Send>);
    /// Tells the OS the job is done, with `retry` asking for another run with backoff.
    /// If the OS stopped it first, it runs again anyway, so `retry` changes nothing.
    fn finish(self: Box<Self>, retry: bool);
}

/// Routes intents with this action to `handler`, which runs on the main thread and must be quick.
///
/// Register it at process start (Makepad: `AppMain::init_process`), since unhandled intents are dropped.
/// Returns false if the action is taken; hosts without [`get_toolkit_components()`] never call it.
pub fn register_intent_handler(
    action: &'static str,
    handler: impl Fn(RawIntent) + Send + Sync + 'static,
) -> bool {
    inner::register_intent_handler(action, handler)
}

/// Routes jobs with this id to `handler`, like [`register_intent_handler()`]; false if the id is taken.
pub fn register_job_handler(job_id: i32, handler: impl Fn(RawJob) + Send + Sync + 'static) -> bool {
    inner::register_job_handler(job_id, handler)
}

/// Runs `f` with the JNI env and `context`, a global ref, or errors with `null_error` if it's null.
fn with_context<F, R>(
    vm: *mut jni::sys::JavaVM,
    context: sys::jobject,
    null_error: &'static str,
    f: F,
) -> Result<R>
where
    F: for<'a, 'b, 'c, 'd> FnOnce(&'a mut JNIEnv<'b>, &'c JObject<'d>) -> R,
{
    if context.is_null() {
        return Err(Error::NullPtr(null_error));
    }
    // SAFETY: we have no option but to trust the pointers from the UI toolkit.
    let (vm, context) = unsafe { (JavaVM::from_raw(vm)?, JObject::from_raw(context)) };
    let mut env = vm.attach_current_thread_permanently()?;
    // A pending exception is the caller's, and we can't make JNI calls on top of it.
    if env.exception_check()? {
        return Err(Error::JavaException);
    }
    Ok(f(&mut env, &context))
}

/// Runs `f` with the Application context that `context.getApplicationContext()` returns.
fn with_application_context_of<F, R>(env: &mut JNIEnv, context: &JObject, f: F) -> Result<R>
where
    F: for<'a, 'b, 'c, 'd> FnOnce(&'a mut JNIEnv<'b>, &'c JObject<'d>) -> R,
{
    let application_context = match env
        .call_method(context, "getApplicationContext", "()Landroid/content/Context;", &[])
        .and_then(|context| context.l())
    {
        Ok(application_context) => env.auto_local(application_context),
        Err(error) => {
            // We log the exception and clear it, so this thread's next JNI call still works.
            if matches!(error, Error::JavaException) {
                let _ = env.exception_describe();
                let _ = env.exception_clear();
            }
            return Err(error);
        }
    };
    if application_context.is_null() {
        return Err(Error::NullPtr("application context"));
    }
    Ok(f(env, &application_context))
}
