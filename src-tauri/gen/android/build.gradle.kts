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
        classpath("com.android.tools.build:gradle:9.5.2")
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.2.10")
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

