# Applied to apps that use :core when they shrink their code with R8.
# JNA and the UniFFI bindings find classes and fields by reflection.
-dontwarn java.awt.*
-keep class com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.** { public *; }
-keep class app.passa.core.** { *; }
