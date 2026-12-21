# UniFFI bindings call into Rust through JNA by name.
-keep class com.sun.jna.** { *; }
-keep class * extends com.sun.jna.** { *; }
-keep class uniffi.pim_ffi.** { *; }
-dontwarn java.awt.**
