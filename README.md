# `robius-android-env`

[![Latest Version](https://img.shields.io/crates/v/robius-android-env.svg)](https://crates.io/crates/robius-android-env)
[![Docs](https://docs.rs/robius-android-env/badge.svg)](https://docs.rs/robius-android-env/latest/robius_android_env/)
[![Project Robius Matrix Chat](https://img.shields.io/matrix/robius-general%3Amatrix.org?server_fqdn=matrix.org&style=flat&logo=matrix&label=Project%20Robius%20Matrix%20Chat&color=B7410E)](https://matrix.to/#/#robius:matrix.org)

This crate provides easy Rust access to Android state (native Java objects) managed by UI toolkits.

# Usage of this crate
This crate exists for two kinds of downstream users:
1. The UI toolkit that exposes its key internal states that hold
   the current Android activity being displayed and the Java VM / JNI environment.
   Either the UI toolkit or the app itself should set these states on startup,
   either by using [ndk-context] or by activating a feature for a specific UI toolkit.
2. The platform feature "middleware" crates that need to access the current activity
   and JNI environment from Rust code in order to interact with the Android platform.

## What middleware crates get
* `with_activity()`: the JNI env and the current Activity,
  which some apps must provide using `set_activity()` (see below).
* `with_application_context()`: the JNI env and the app's Application context,
  which on Makepad also works with no Activity, e.g. in a process started for a broadcast.
* `get_toolkit_components()`, `register_intent_handler()` and `register_job_handler()`:
  the UI toolkit's Android components that hand intents and jobs to Rust, if it ships any.

## Supported UI toolkits
* [Makepad]: enable the `makepad` Cargo feature.
* UI toolkits compatible with [ndk-context]: supported by default,
  but apps that use [android-activity] must call `set_activity()` (see below).
* Others coming soon! (in the meantime, see below)

## Usage of this crate for other UI toolkits
For any other UI toolkits that support [ndk-context], you don't need to enable any cargo features.
However, either your application code or the UI toolkit must manually initialize the Android context
owned by [ndk-context], i.e., by invoking [`initialize_android_context()`](https://docs.rs/ndk-context/latest/ndk_context/fn.initialize_android_context.html).
Some UI toolkits automatically do this for you, typically via the [ndk-glue] crate.
While it isn't set, ndk-context panics when asked for it; this crate catches that
and returns an error instead, unless your app sets `panic = "abort"`.

[android-activity] 0.6.1 and later only give [ndk-context] the Application, not the Activity.
If your app uses it (e.g., through winit, egui, or Bevy), call `set_activity()` in `android_main`,
or else `with_activity()` returns an error:
```rust
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    // SAFETY: `app` keeps this reference to its Activity valid.
    unsafe { robius_android_env::set_activity(app.activity_as_ptr()) }.unwrap();
    // ...
}
```

[Makepad]: https://github.com/makepad/makepad/
[android-activity]: https://docs.rs/android-activity/latest/android_activity/
[ndk-context]: https://docs.rs/ndk-context/latest/ndk_context/
[ndk-glue]: https://crates.io/crates/ndk-glue
