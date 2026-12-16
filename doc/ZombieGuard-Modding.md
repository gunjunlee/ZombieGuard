# ZombieGuard · 모드 개발 가이드 / Mod developer guide

이 문서는 함께 배포된 ZombieGuard 릴리스에 적용됩니다. 예제는 Project Zomboid Build 42.23과 JDK 25를 기준으로 작성했습니다. [English](#english)

## 한국어

### 어떤 방식으로 배포할까?

- **Lua와 리소스**만 쓰면 일반 창작마당 모드로 배포하세요. Java 의존성을 추가할 필요가 없습니다.
- **Java로 게임 메서드를 수정**한다면 아래의 `@Patch` 패키지를 배포하세요. ZombieGuard가 로더를 제공합니다. 로더의 모드 ID는 `ZombieBuddy`입니다. 같은 프로필에서 원본 로더를 함께 켜지 마세요.
- **별도 설치기**가 필요하면 파일 배치와 설정 생성만 맡기세요. 이름 있는 프로필에서 사용자가 설치 파일을 고르면 해당 폴더 전체가 읽기 전용 `MOD_DIR`로 복사됩니다. 작업 위치는 임시 게임 사본 `GAME_DIR`입니다. 제한 모드는 단순 파일 명령만 처리합니다. 실제 셸은 macOS·Linux에서 Bash, Windows에서 CMD를 사용합니다. 대화형 입력, 다운로드, Python 실행 환경, 게임 JAR 및 네이티브 라이브러리 교체를 전제로 하지 마세요. `zombieguard.args`에는 `-Dzg.mod.*` 속성만 추가할 수 있습니다.
- 셸 설치 후 해당 프로필에서만 파일을 제외하려면 게임 사본 루트의 `zombieguard.remove`에 기존 데이터 파일의 상대 경로를 UTF-8로 한 줄에 하나씩 적으세요. Windows에서 `del`이 거부되면 `>zombieguard.remove echo media/old.txt`로 지정할 수 있습니다. 원본은 유지됩니다.

### 첫 Java 모드

1. 아래 공통 예제대로 빈 디렉터리에 소스와 메타데이터를 만드세요. 패치 클래스는 `javaPkgName`과 같은 패키지에 둡니다. 소스의 `example.hello`와 모드 ID는 고유한 이름으로 바꾸세요.
2. 해당 릴리스와 일치하는 ZombieGuard 창작마당 항목의 `mods/ZombieBuddy/libs/ZombieBuddy.jar`를 컴파일 경로에 지정하세요. 이 JAR과 게임 파일은 모드에 포함하지 마세요.
3. 빌드 후 `HelloGuard`만 배포하세요. 게임을 완전히 종료하고 새 프로필에서 **모드 → 폴더 추가 → HelloGuard → 적용**을 선택하세요. 서명 없는 일반 JAR은 기본 차단됩니다. 직접 만든 테스트 JAR을 확인할 때만 고급 설정에서 허용하고 실행 시 해시를 확인하세요. 서명 오류는 이 설정으로 해제되지 않습니다.
4. 예제는 로딩 문구가 갱신될 때 로그 표식을 남깁니다. 로그와 실제 동작을 모두 확인하고, 적용하지 않은 두 번째 프로필에서도 비교하세요. 프로필에 복사된 모드는 원본을 다시 빌드해도 바뀌지 않습니다. 선택 해제 후 적용하고 새 파일을 다시 설치하세요.

### 에이전트 기반 모드 이식

PZO 같은 독립 엔진은 창작마당 Lua 구성 요소와 Java 최적화 기능을 따로 설명하세요. 기존 에이전트 JAR의 이름만 바꾸거나 `Premain-Class`를 추가해도 로더용 패치가 되지 않습니다. 변경하려는 게임 메서드마다 진입·종료 동작을 분리하고 아래 허용 범위에서 `@Patch`로 구현하세요. 필드 추가, 임의 바이트코드 변환, 네이티브 가속처럼 그대로 옮길 수 없는 기능은 끄고 지원 범위를 명시하세요. Steam 실행 옵션이나 게임 앱을 수정하지 마세요.

실행 승인을 받은 Java 코드는 게임과 같은 JVM에서 프로필 데이터를 읽고 바꿀 수 있습니다. 각 모드가 독립된 보안 영역에서 동작하지 않습니다. 검사·서명·패치 대상 확인은 안전을 보증하지 않습니다.

## English

This guide applies to the accompanying release. The example targets Project Zomboid Build 42.23 and JDK 25.

### Choose a distribution format

- Ship Lua and media through the Workshop without adding a Java dependency.
- For Java method changes, package `@Patch` classes as shown below. ZombieGuard provides the loader under the mod ID `ZombieBuddy`. Leave the original loader disabled.
- Keep installers limited to placing files and writing settings. A named profile copies the selected script’s whole directory into read-only `MOD_DIR` and runs it in a temporary game copy, `GAME_DIR`. Restricted mode supports simple file operations. Script mode uses Bash on macOS and Linux or CMD on Windows. Avoid dependencies on interactive input, downloads, Python, or replacing game JARs or native libraries. Only append `-Dzg.mod.*` properties to `zombieguard.args`.
- To exclude files only from this profile after shell installation, list existing data files in `zombieguard.remove` at the game copy root. Use UTF-8 and one relative path per line. On Windows, use `>zombieguard.remove echo media/old.txt` when CMD denies `del`. The original files remain intact.

### Build and verify a Java mod

1. Create the shared example below in an empty directory. Keep the patch class in the exact `javaPkgName` package. Use unique names for your package and mod ID.
2. Compile against `mods/ZombieBuddy/libs/ZombieBuddy.jar` from the matching ZombieGuard Workshop item. Keep the loader and game files out of your distribution.
3. Ship only `HelloGuard`. Quit the game, create a fresh profile and choose **Mods → Add folder → HelloGuard → Apply**. Unsigned ordinary JARs are blocked by default. For a local build you trust, allow unsigned mods in Advanced and verify the hash at launch. Invalid signatures remain blocked.
4. Check the example’s log marker when the target runs. Check actual behavior in a second profile without the mod. After rebuilding, deselect and apply, then reinstall. Profile copies do not follow changes to the source files.

### Port an agent-based engine

Document the Workshop Lua component separately from the Java engine. Renaming an agent JAR or adding `Premain-Class` cannot convert it into a loader patch. Map each supported behavior to an exact game method and use entry or exit hooks. Disable features that require adding fields, arbitrary bytecode rewriting or native acceleration until an equivalent supported API exists. Leave Steam launch options and the installed game untouched.

Approved Java code runs in the game JVM and can read and change profile data. Mods share that process. Scans, signatures and target checks cannot guarantee safety.

## 공통 예제 / Shared example

```text
src/example/hello/HelloPatch.java
HelloGuard/42/mod.info
HelloGuard/42/media/java/HelloGuard.jar
HelloGuard/common/
```

**HelloGuard/42/mod.info**

```ini
name=Hello Guard
id=HelloGuard
require=\ZombieBuddy
javaJarFile=media/java/HelloGuard.jar
javaPkgName=example.hello
```

**src/example/hello/HelloPatch.java**

```java
package example.hello;

import me.zed_0xff.zombie_buddy.annotations.Patch;

@Patch(className = "zombie.GameWindow", methodName = "DoLoadingText")
public final class HelloPatch {
    @Patch.OnExit
    public static void exit(String text) {
        System.out.println("[HelloGuard] loading text updated");
    }
}
```

**빌드 / Build**

빈 `classes` 폴더와 위 디렉터리를 먼저 만드세요. 아래 JAR 경로를 실제 경로로 바꾸세요.
Create an empty `classes` directory and the directories above. Replace the loader JAR path with your own.

```sh
javac -proc:none --release 25 -cp "path/to/ZombieBuddy.jar" -d classes src/example/hello/HelloPatch.java
jar --create --file HelloGuard/42/media/java/HelloGuard.jar -C classes .
```

## 패치 범위 / Patch scope

게임 JAR의 `zombie.*` 클래스에서 정확한 클래스명과 메서드명 또는 `<init>`을 지정하세요. 아래는 추가로 허용된 게임 라이브러리 메서드입니다. 와일드카드, 정규식, 다른 모드와 로더 및 JDK 클래스는 지원하지 않습니다. 허용되지 않은 패치가 하나라도 있으면 해당 모드 JAR 로딩이 거부됩니다.

Use the exact binary class name and a literal method name or `<init>` for classes under `zombie.*` in the game JAR. The table lists additional game library hooks. Wildcards, regular expressions, other mods, loader classes and JDK classes are outside the supported scope. One disallowed patch rejects the mod JAR.

| 클래스 / Class | 메서드 / Methods |
|---|---|
| `org.lwjglx.input.Keyboard` | `isKeyDown` |
| `org.lwjglx.opengl.Display` | `updateMouseCursor`, `update`, `imguiEndFrame` |
| `fmod.fmod.FMODManager` | `tick`, `loadSound` |
| `fmod.fmod.FMODSoundEmitter` | `tick` |
| `fmod.fmod.SoundListener` | `tick` |
| `se.krka.kahlua.integration.LuaCaller` | `protectedCallVoid` |
| `se.krka.kahlua.j2se.KahluaTableImpl` | `rawget` |
