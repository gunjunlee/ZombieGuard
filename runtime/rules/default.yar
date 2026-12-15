// Built-in YARA-X rules for Secure ZombieBuddy.
// These rules are advisory indicators, NOT a safety verdict. Every mod still
// runs inside the OS sandbox. Rule names map to severities in scanner.rs.

rule szb_credential_paths {
    meta:
        description = "References common credential or browser-data paths"
        severity = "high"
    strings:
        $ssh1 = ".ssh/id_rsa" ascii nocase
        $ssh2 = ".ssh/id_ed25519" ascii nocase
        $ssh3 = ".ssh/authorized_keys" ascii nocase
        $aws = ".aws/credentials" ascii nocase
        $gcloud = "gcloud/credentials" ascii nocase
        $chrome = "Application Support/Google/Chrome" ascii nocase
        $firefox = "Application Support/Firefox" ascii nocase
        $cookies = "Login Data" ascii
        $keychain = "Library/Keychains" ascii
        $shadow = "/etc/shadow" ascii
        $gitcred = ".git-credentials" ascii nocase
        $netrc = ".netrc" ascii nocase
        $discord = "discord/Local Storage" ascii nocase
        $telegram = "Telegram Desktop/tdata" ascii nocase
    condition:
        any of them
}

rule szb_process_execution {
    meta:
        description = "References Java process execution APIs or shell commands"
        severity = "high"
    strings:
        $pb = "java/lang/ProcessBuilder" ascii
        $pi = "java/lang/ProcessImpl" ascii
        $shell1 = "/bin/sh" ascii
        $shell2 = "/bin/bash" ascii
        $cmd = "cmd.exe" ascii nocase
        $powershell = "powershell" ascii nocase
        $nc = "nc -e" ascii
    condition:
        any of them
}

rule szb_lua_dangerous {
    meta:
        description = "References dangerous Lua APIs or shell execution"
        severity = "high"
    strings:
        $osexec = "os.execute" ascii
        $popen = "io.popen" ascii
        $loadstring = "loadstring" ascii
        $loadfile = "loadfile" ascii
        $dofile = "dofile" ascii
        $filewriter = "getFileWriter" ascii
        $filereader = "getFileReader" ascii
        $getenv = "os.getenv" ascii
        $loadlib = "package.loadlib" ascii
    condition:
        any of them
}

rule szb_network_access {
    meta:
        description = "References Java networking APIs"
        severity = "high"
    strings:
        $sock = "java/net/Socket" ascii
        $url = "java/net/URL" ascii
        $http = "java/net/http/HttpClient" ascii
        $net = "sun/nio/ch/Net" ascii
        $ssl = "javax/net/ssl/SSLSocket" ascii
        $urlconn = "java/net/URLConnection" ascii
    condition:
        any of them
}

rule szb_native_library_load {
    meta:
        description = "Loads native libraries"
        severity = "high"
    strings:
        $loadlib = "loadLibrary" ascii
        $sysload = "java/lang/System" ascii
        $jna = "com/sun/jna" ascii
        $ffm = "java/lang/foreign" ascii
        $jni = "JNIEnv" ascii
    condition:
        any of ($jna, $ffm, $jni) or all of ($loadlib, $sysload)
}

rule szb_dynamic_class_loading {
    meta:
        description = "Defines or loads classes dynamically"
        severity = "high"
    strings:
        $define = "defineClass" ascii
        $unsafe1 = "sun/misc/Unsafe" ascii
        $unsafe2 = "jdk/internal/misc/Unsafe" ascii
        $lookup = "MethodHandles$Lookup" ascii
        $cl = "java/lang/ClassLoader" ascii
    condition:
        any of them
}

rule szb_persistence_paths {
    meta:
        description = "References OS persistence locations"
        severity = "high"
    strings:
        $la = "LaunchAgents" ascii
        $ld = "LaunchDaemons" ascii
        $run = "CurrentVersion\\Run" ascii nocase
        $cron = "crontab" ascii nocase
        $systemd = "systemd/user" ascii nocase
        $bashrc = ".bashrc" ascii nocase
        $profile = ".bash_profile" ascii nocase
        $zshrc = ".zshrc" ascii nocase
    condition:
        any of them
}

rule szb_obfuscated_blob {
    meta:
        description = "Contains very long base64-like or hex-like literals"
        severity = "low"
    strings:
        $b64 = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA" ascii
        $hex = "00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000" ascii
    condition:
        any of them
}

rule szb_native_binary {
    meta:
        description = "Contains an embedded native executable or library header"
        severity = "high"
    strings:
        $elf = { 7F 45 4C 46 }
        $macho64 = { CF FA ED FE }
        $macho32 = { CE FA ED FE }
        $pe = { 4D 5A 90 00 }
    condition:
        any of them
}
