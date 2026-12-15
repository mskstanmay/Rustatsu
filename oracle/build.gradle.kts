plugins {
    kotlin("jvm") version "2.2.10"
    application
}

kotlin {
    jvmToolchain(21)
}

// The exact kotatsu-parsers commit pinned by the final Kotatsu release (9.4.1).
// Override with -PparsersVersion=<commit> to compare against another revision.
val parsersVersion: String = (findProperty("parsersVersion") as String?) ?: "4d1e521aef"

dependencies {
    implementation("com.github.KotatsuApp:kotatsu-parsers:$parsersVersion")
    // kotatsu-parsers declares these as `implementation`, so they are not exported.
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.10.2")
    implementation("com.squareup.okhttp3:okhttp:5.1.0")
    implementation("com.squareup.okio:okio:3.16.0")
    implementation("org.json:json:20240303")
    implementation("org.jsoup:jsoup:1.21.2")
    implementation("androidx.collection:collection:1.5.0")
}

application {
    mainClass.set("org.rustatsu.oracle.OracleKt")
    // Upstream parses some dates in the JVM default zone; pin it for stable diffs.
    applicationDefaultJvmArgs = listOf("-Duser.timezone=UTC", "-Dfile.encoding=UTF-8", "-Dstdout.encoding=UTF-8")
}
