# Keep JNI bridge class and native methods intact under R8/ProGuard
-keep class io.github.asteng88.bindery.core.BinderyBridge { *; }
-keep class io.github.asteng88.bindery.core.** { *; }
