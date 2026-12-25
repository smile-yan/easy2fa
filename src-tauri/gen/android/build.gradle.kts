buildscript {
    repositories {
        val easy2faLocalRepo = File(System.getProperty("user.home"), ".m2/easy2fa-local-repo")
        if (easy2faLocalRepo.isDirectory) maven { url = uri(easy2faLocalRepo) }
        maven { url = uri("https://maven.aliyun.com/repository/google") }
        maven { url = uri("https://maven.aliyun.com/repository/central") }
        google()
        mavenCentral()
    }
    dependencies {
        classpath("com.android.tools.build:gradle:8.11.0")
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:1.9.25")
    }
}

allprojects {
    repositories {
        val easy2faLocalRepo = File(System.getProperty("user.home"), ".m2/easy2fa-local-repo")
        if (easy2faLocalRepo.isDirectory) maven { url = uri(easy2faLocalRepo) }
        maven { url = uri("https://maven.aliyun.com/repository/google") }
        maven { url = uri("https://maven.aliyun.com/repository/central") }
        google()
        mavenCentral()
    }
}

tasks.register("clean").configure {
    delete("build")
}

