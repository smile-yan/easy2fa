plugins {
    `kotlin-dsl`
}

gradlePlugin {
    plugins {
        create("pluginsForCoolKids") {
            id = "rust"
            implementationClass = "RustPlugin"
        }
    }
}

repositories {
    val easy2faLocalRepo = File(System.getProperty("user.home"), ".m2/easy2fa-local-repo")
    if (easy2faLocalRepo.isDirectory) maven { url = uri(easy2faLocalRepo) }
    google()
    mavenCentral()
}

dependencies {
    compileOnly(gradleApi())
    implementation("com.android.tools.build:gradle:8.11.0")
}

