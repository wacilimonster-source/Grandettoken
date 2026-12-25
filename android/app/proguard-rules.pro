# Grandettoken Sync Android R8 rules

# Keep kotlinx.serialization serializers & @Serializable models
-keepattributes *Annotation*, InnerClasses
-dontnote kotlinx.serialization.AnnotationsKt
-keepclassmembers class kotlinx.serialization.json.** {
    *** Companion;
}
-keepclasseswithmembers class kotlinx.serialization.json.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep,includedescriptorclasses class com.wacil.grandettoken.sync.**$$serializer { *; }
-keepclassmembers class com.wacil.grandettoken.sync.** {
    *** Companion;
}
-keepclasseswithmembers class com.wacil.grandettoken.sync.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep class com.wacil.grandettoken.sync.sync.RemoteLinkKindSerializer { *; }
-keepclassmembers enum com.wacil.grandettoken.sync.** {
    public static **[] values();
    public static ** valueOf(java.lang.String);
}

# Keep ViewModel, WorkManager Workers & AppWidgetProviders instantiated via reflection
-keep class com.wacil.grandettoken.sync.SyncViewModel {
    public <init>(android.app.Application);
}
-keep class com.wacil.grandettoken.sync.sync.SyncWorker { *; }
-keep class com.wacil.grandettoken.sync.widget.WidgetRefreshWorker { *; }
-keep class com.wacil.grandettoken.sync.widget.StripWidgetProvider { *; }
-keep class com.wacil.grandettoken.sync.widget.CardWidgetProvider { *; }

# Keep ZXing embedded scanner activities & custom views referenced from XML
-keep class com.journeyapps.barcodescanner.** { *; }
-keep class com.google.zxing.client.android.** { *; }

# OkHttp optional platform providers not present on Android
-dontwarn org.bouncycastle.**
-dontwarn org.conscrypt.**
-dontwarn org.openjsse.**
-dontwarn javax.annotation.**
