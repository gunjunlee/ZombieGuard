# ZombieGuard 배포와 로컬 검증

다음 배포부터 `scripts/release.py`가 한·영 개발자 문서 [ZombieGuard-Modding.md](ZombieGuard-Modding.md)를 앱 ZIP과 함께 별도 릴리스 파일로 올립니다. 문서의 SHA-256도 검증하므로 초안 생성과 재개 사이에 문서를 변경하면 게시가 중단됩니다.

싱글플레이 저장과 멀티플레이 직접 접속을 확인하는 비공개 테스트용입니다. [사용자 설명서](PLAY.md)와 [플랫폼별 결과](../ROADMAP.md)를 먼저 확인하세요. 구독자는 SteamCMD나 개발 도구를 설치할 필요가 없습니다.

## Mac에서 한 번에 배포하기

저장소 루트에서 `./deploy`를 실행하세요. 게시 없이 빌드와 게임 테스트만 하려면 `./deploy --check`를 실행하세요. 이때 로컬에서 빌드한 로더로 개발자 문서의 Java 예제를 컴파일하고 `mod.info`와 허용 메서드 표를 검사합니다. 예제 모드는 실행하지 않습니다. 문서와 코드가 일치하지 않으면 패키징을 중단합니다.

- 대상은 [기존 창작마당 항목 3857007411](https://steamcommunity.com/sharedfiles/filedetails/?id=3857007411)과 [공개 앱 저장소](https://github.com/gunjunlee/ZombieGuard-Releases/releases)입니다. 새 항목을 만들지 않습니다. 처음 설정할 때 Steam 로그인 이름을 입력하세요. 구독 폴더가 없으면 항목 페이지가 열립니다. Steam 다운로드가 끝난 뒤 Enter를 누르세요.
- GitHub CLI 로그인, 유효한 Developer ID Application 인증서와 Xcode가 필요합니다. Apple 공증용 키체인 프로필이 없으면 `notarytool`이 등록 절차를 시작합니다. 프로필 이름은 `ZombieGuard`입니다. Steam 비밀번호와 Steam Guard 코드는 SteamCMD에만 입력하세요.
- JDK 25와 게임 설치를 확인하고 로컬 게임 테스트를 마친 뒤 Mac 앱에 서명하고 공증합니다. 현재 버전이 이미 공개됐다면 새 버전 번호를 물어보고 `java/VERSION`을 갱신합니다.
- 마지막에 표시되는 버전과 ZIP 목록을 확인하세요. **y를 입력하면 Steam 항목을 갱신하고 구독본 검증 후 앱을 공개합니다.** Steam 항목의 공개 범위는 유지됩니다. 기존 GitHub 초안이 있으면 같은 파일로 검증과 공개만 재개합니다. Steam 업로드가 실패했다면 Steam 상태를 먼저 확인하세요.
- Mac 앱과 Windows·Linux의 x86_64 및 ARM64 ZIP을 같은 버전과 JAR로 빌드합니다. 한 대상이라도 실패하면 게시를 중단합니다. 기존 초안 재개 시에는 초안에 있는 파일만 사용합니다. 창작마당 한국어 설명은 아래 언어별 안내에 따라 등록합니다.
- 기본 설치 위치가 다르면 `JAVA_HOME`, `STEAMAPPS`, `STEAMCMD`, `STEAM_USER`를 지정하세요. 경로와 계정명은 이 Mac의 `~/.config/zombieguard/deploy.json`에 저장합니다. 비밀번호는 저장하지 않습니다.

아래는 단계별 수동 절차입니다. 기존 항목을 업데이트할 때는 2단계의 최초 생성 명령을 실행하지 마세요.

## 게시 전 세 운영체제에서 테스트하기

Mac에서 `./deploy --local`을 실행하세요. `build/launcher/`에 현재 Mac용 앱과 Windows·Linux용 x86_64 및 ARM64 앱을 각각 `-local.zip`과 SHA-256 파일로 만듭니다. Steam 업로드, 로그인, 공증, GitHub 게시를 하지 않습니다. ZIP 전체를 새 폴더에 풀어 실행합니다. 로더는 포함되고 창작마당 구독은 필요 없습니다. 정품 게임은 별도로 설치해야 합니다.

교차 빌드는 대상 OS에서의 게임 실행을 보장하지 않습니다. 특히 ARM64용 게임과 JVM, 그래픽 드라이버 호환 여부는 해당 장비에서 확인하세요. Linux에는 Bubblewrap이 필요합니다. `./deploy --check`는 이 Mac용 테스트 ZIP과 실제 게임만 검사합니다. `./deploy`는 공개 배포 절차입니다.

### 새 Mac의 교차 컴파일 도구 설치

Rust 1.95, JDK 25, Xcode 명령줄 도구, Python 3.12, uv, GitHub CLI와 게임 설치가 필요합니다. 아래 명령은 처음 한 번만 실행합니다.

```sh
rustup target add x86_64-pc-windows-gnullvm aarch64-pc-windows-gnullvm x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu
tools="$HOME/.local/share/zombieguard/toolchains"
mkdir -p "$tools"
(
  set -e
  cd "$tools"
  archive=llvm-mingw-20261215-ucrt-macos-universal.tar.xz
  gh release download 20261215 -R mstorsjo/llvm-mingw -p "$archive"
  echo "b4351e7d29b9b0a706802a29e9006b0c617e06608d8d781d521d463c783bf46c  $archive" | shasum -a 256 -c -
  tar xf "$archive"
  uv venv --python 3.12 zig
  uv pip install --python zig/bin/python ziglang==0.14.1 cargo-zigbuild==0.25.0
  ln -s ../lib/python3.12/site-packages/ziglang/zig zig/bin/zig
)
```

## 1. 테스트용 앱 만들기

저장소 루트에서 실행합니다. JDK 25, Rust 1.95, C 컴파일러, Python 3.10 이상과 정품 Build 42.23이 필요합니다. 아래는 Mac 기본 Steam 경로 기준입니다. 픽셀 그림을 수정한 경우 먼저 `python3 scripts/draw_preview.py`를 실행합니다. `JAVA_HOME`은 설치한 JDK 25를 가리켜야 합니다.

```sh
export SZB_GAME_DIR="$HOME/Library/Application Support/Steam/steamapps/common/ProjectZomboid/Project Zomboid.app/Contents"
export PZ_CLASSPATH="$SZB_GAME_DIR/Java/projectzomboid.jar"
```

**반복 검사**는 해당 OS에서 게임을 종료한 뒤 아래 한 줄로 실행합니다. Windows에서는 Git Bash를 사용하세요. 첫 실행 전에는 ZombieGuard로 게임을 켜고 약관을 직접 확인해야 합니다.

```sh
bash scripts/build-launcher.sh --test
```

런처 창에서 메모리와 모드 선택을 바꾼 뒤 다시 열어 확인합니다. 테스트용 ZIP을 만들고 해시를 대조한 뒤 임시 폴더에 풀어 실제 게임을 네 번 실행합니다. 마지막에 `PASS world continue`가 나와야 합니다. 창작마당에는 올리지 않습니다.

**배포 전 전체 점검**에는 다음 명령도 사용합니다.

```sh
cargo build --locked --manifest-path runtime/Cargo.toml --bins
java/gradlew -p java --no-daemon unitTest test_vanilla test_patched shadowJar
python3 -m unittest discover -s tests
bash scripts/verify-security-tests.sh
SZB_TEST_MXC=1 SZB_TEST_METAL=1 bash scripts/ci-java.sh
python3 scripts/prepare_workshop.py
python3 scripts/workshop_meta.py
python3 scripts/workshop_meta.py --check
python3 scripts/upload_workshop.py
bash scripts/build-launcher.sh --local
```

마지막 두 명령은 업로드 모의 실행과 로컬 빌드입니다. `workshop_meta.py`는 VDF 내용을 출력하며 Steam에 접속하지 않습니다. 창작마당에 올라가는 파일은 `build/workshop/Contents` 아래의 포크 모드뿐입니다. 미리보기와 VDF는 그 바깥에 있습니다. 테스트에는 빌드한 에이전트가 들어 있는 `build/launcher/*-local.zip`을 사용하세요.

Mac에서는 위의 `SZB_TEST_METAL=1` 검사 중 작은 창이 잠시 표시됩니다. macOS가 창을 실제 화면에 표시했는지도 검사합니다. ZIP을 새 폴더에 풀어 아래 순서로 검사합니다.

```sh
cd build/launcher
shasum -a 256 -c *-local.zip.sha256
out=$(mktemp -d)
ditto -x -k ZombieGuard-3.0.0-beta3-macos-arm64-local.zip "$out"
cd ../..
app="$out/ZombieGuard.app"
bin="$app/Contents/MacOS/szb-launch"
python3 "$app/Contents/Resources/checks/check_game.py"
python3 tests/selector/check.py "$bin"
open "$app"
```

`ready`는 게임 설치, 에이전트 해시와 격리 정책을 검사합니다. `play-smoke`는 게임 초기화와 `ZBSPEC_RESULT 3/0/0/sp`를 확인하는 용도입니다. `render-test`는 초기화 뒤 첫 약관 화면에서 90회 그리기 콜백을 기다렸다가 약관을 수락하지 않고 종료합니다. 화면을 직접 확인하고 싶으면 앱에서 모드 없이 **실행**을 누르세요. 게임이 보여주는 약관은 직접 검토합니다. 새 월드에서 이동, 일시정지, 메뉴 복귀와 종료를 확인한 다음 검토한 모드만 하나씩 추가합니다. 정상 종료 후 **실행**을 다시 눌러 이어하기, 키, 음량, 약관 선택과 모드 설정을 확인하세요. 자동 검사용 `play-smoke`와 `render-test`는 전용 저장 공간을 건드리지 않습니다. 소스 트리에서 빠르게 테스트할 때는 `./scripts/play-local.sh --check`, `./scripts/play-local.sh --smoke tests/zbspec/fixture`, `./scripts/play-local.sh`를 사용할 수 있습니다.

`tests/selector/check.py`는 Mac에서 임시 저장 공간을 사용해 세 번 실행합니다. 첫 화면에서 실제 모드 목록을 읽고 테스트 모드와 필수 모드를 켭니다. 두 번째 실행에서 상태를 확인한 뒤 끄고 세 번째 실행에서 다시 확인합니다. 약관을 수락하거나 구독 모드를 실행하지 않습니다.

Steam 연결 후 **플레이**를 누르고 ZombieGuard에서 **세이브 가져오기**가 보이는지 확인하세요. **실행**을 눌러 게임 첫 화면을 확인하세요. 월드에 들어가기 전에 **중지**를 누르고 게임 창이 닫히는지, 버튼이 **플레이**로 바뀌는지, 다시 시작할 수 있는지 확인하세요. 90회 그리기 검사만으로는 창 표시와 종료 동작을 확인할 수 없습니다.

멀티플레이는 허가받은 Steam 비사용 서버 한 곳을 선택합니다. 앱에서 **멀티플레이**를 누르고 서버 IPv4 주소와 포트 하나를 입력한 뒤 게임 목록에서 선택하세요. 포트는 기본 `16261` 또는 `16262`입니다. 서버를 바꾸려면 게임을 다시 실행하세요. 실제 월드 입장과 재접속을 확인하기 전까지 연결 시험만 완료한 것으로 기록합니다. Steam 초대와 호스팅은 지원하지 않습니다.

### Windows와 Linux에서 확인하기

현재 두 버전 모두 공개 보류 중입니다. Linux에서는 보호 기능을 켰을 때 테스트 창이 화면에 연결되지 않았습니다. Windows는 일반 사용자 계정에서 실제 실행과 창 표시를 확인해야 합니다. [플랫폼별 검사 결과](../ROADMAP.md)를 참고하세요.

1. **GitHub 자동 검사**는 PR, master 반영, 주간 일정에 실행됩니다. 수동 실행은 **Actions → CI → Run workflow**입니다. 비공개 저장소의 [포함 사용량과 비용](https://docs.github.com/en/billing/concepts/product-billing/github-actions)을 먼저 확인하세요. Windows x64, Ubuntu와 macOS에서 런처 창을 열고 설정 저장, 모드 검색과 선택, 재시작, 실행 버튼과 테스트 프로그램 종료를 점검합니다. Ubuntu는 가상 화면을 씁니다. Windows 11 ARM, Ubuntu와 macOS에서는 보호 기능을 켠 런처로 작은 Java 프로그램을 두 번 실행해 한글 경로에 쓴 파일과 음량 설정이 유지되는지 확인합니다. 실제 게임, Steam 계정과 사용자 데이터는 CI에 보내지 마세요.
2. **테스트용 ZIP 만들기**. 각 OS에서 같은 커밋으로 빌드합니다. Windows는 Windows 11 x64와 MSVC, Windows SDK, Git Bash를 사용합니다. Linux는 일반 사용자로 실행하며 Debian 계열에서는 `build-essential pkg-config libssl-dev bubblewrap`이 필요합니다. `SZB_GAME_DIR`은 해당 Steam 설치의 `steamapps/common/ProjectZomboid` 폴더, `PZ_CLASSPATH`는 그 안의 `projectzomboid.jar`입니다. 위 빌드 명령에서 Metal 검사는 Mac에서만 사용합니다. 다른 OS에서는 `SZB_TEST_MXC=1 bash scripts/ci-java.sh`로 두 Java 실행 검사를 모두 진행하세요. 실패한 검사가 있으면 공개를 보류합니다.
3. **빌드 도구 없이 반복 검사**도 가능합니다. 정품 게임과 화면 출력이 가능한 각 OS에서 해당 `-local.zip`의 SHA-256을 확인하고 새 폴더에 압축을 풉니다. 테스트용 ZIP에만 검사 도구와 테스트 모드 세 개가 들어 있습니다. 저장소 접근 권한은 필요 없습니다.

실행 파일이 있는 폴더에서 아래 명령 하나를 실행합니다. 검사에는 Python 3.10 이상이 필요합니다.

| 환경 | 검사 명령 |
| --- | --- |
| Windows PowerShell | `py -3 .\checks\check_game.py` |
| Linux 터미널 | `python3 checks/check_game.py` |

정상이라면 `probe`, `ready`, `play-smoke`, `render-test`, `world new`, `world continue`가 차례대로 통과합니다. 보호 기능, 게임 파일, 초기화와 첫 화면을 검사한 뒤 새 월드를 저장하고 게임을 완전히 종료합니다. 다음 실행에서 이어하기로 들어가 캐릭터와 월드, 가방 속 연필에 붙인 표식이 모두 같은지 확인합니다. 두 번 모두 180프레임 이상, 게임 업데이트 100회 이상, 시간 진행과 캐릭터 저장 파일의 무결성을 확인합니다.

월드 검사에는 전용 설정에 기록된 기존 약관 선택 한 줄만 복사합니다. 기록이 없으면 `BLOCKED`로 멈춥니다. 원본 세이브와 구독 모드는 불러오지 않습니다. 두 번의 월드 실행에만 임시 에이전트 복사본을 쓰며, 정상 초기화 뒤 로딩 완료 화면의 클릭을 자동 처리합니다. 원본 JAR은 변경하지 않습니다. 실패한 단계에서 멈추면 해당 OS의 배포를 보류하세요.

실제 Steam 플레이와 중지, 물리 키보드 입력, 전체 화면 전환, 그래픽 출력과 멀티플레이 접속은 별도 확인이 필요합니다. OS 버전, CPU 종류, 게임 빌드, GPU, 실패한 단계만 기록하고 세이브나 전체 로그는 전달하지 마세요. Windows x64, Windows ARM64, Linux 기본 실행, Proton 결과는 각각 구분합니다.

### Mac 배포 서명과 Apple 공증

Mac마다 한 번 설정합니다. Xcode와 명령줄 도구가 필요합니다. 다음 명령에서 개인 키가 연결된 유효한 **Developer ID Application** 인증서가 하나인지 확인하세요. 인증서 이름 끝 괄호 안의 값이 팀 ID입니다.

```sh
security find-identity -v -p codesigning
```

[Apple 계정](https://account.apple.com/)의 **로그인 및 보안 → 앱 암호**에서 [공증용 앱 암호를 발급](https://support.apple.com/ko-kr/102654)하세요. 아래 두 예시 값을 개발자 계정 이메일과 팀 ID로 바꿔 실행하세요. 터미널에 암호 입력 안내가 뜨면 앱 암호를 입력하세요. Apple 계정 로그인 암호를 입력하지 마세요. 암호는 키체인에만 저장하고 스크립트, 명령행 인수, Git에 넣지 마세요.

```sh
xcrun notarytool store-credentials ZombieGuard --apple-id 'developer@example.com' --team-id 'YOURTEAMID'
```

최초 비공개 항목을 만들고 해당 ID로 준비한 뒤 **`bash scripts/build-launcher.sh`**를 실행하면 Mac에서는 다음 과정이 자동으로 진행됩니다.

1. 보조 실행 파일 두 개와 앱을 순서대로 Developer ID로 서명합니다. 강화된 런타임과 타임스탬프를 사용합니다.
2. 서명을 확인하고 서명한 모드 검사기로 임시 Lua 파일을 검사합니다. 통과하면 구독용 앱 ZIP을 Apple에 제출합니다. 공증이 승인될 때까지 기다린 다음 앱에 공증 티켓을 첨부합니다.
3. 최종 ZIP을 새 폴더에 다시 풀고 서명, 공증 티켓, Gatekeeper 검증을 진행합니다. 통과한 ZIP과 해당 SHA-256을 `build/launcher/`에 남깁니다. 실패 시 기존 배포본을 새 빌드로 착각하지 않도록 빌드 종료 상태를 확인하세요.

공증 거절 시 출력된 제출 ID로 `xcrun notarytool log 제출ID --keychain-profile ZombieGuard`를 실행해 원인을 확인하세요. `--local`과 `--test`는 로컬 임시 서명만 적용하며 Apple에 제출하지 않습니다. 이 빌드 명령은 Steam이나 GitHub에 게시하지 않습니다.

### 공개 전 확인표

- [ ] [원본 버전의 MIT 고지](https://github.com/zed-0xff/ZombieBuddy/blob/c404342fb616cf1227da3072d4167d90feef5e8d/LICENSE.txt), [모딩 정책 4조](https://projectzomboid.com/blog/modding-policy/), [Steam 약관 6.D](https://store.steampowered.com/subscriber_agreement/#6)를 검토하고 각 구성 요소의 배포 권한을 확인합니다. 창작마당 설명에 원작자와 원본 저장소 이름 및 커밋가 있는지 확인합니다.
- [ ] 창작마당 파일과 앱에 `LICENSE.txt`, `CREDITS.txt`가 있는지 확인합니다. 앱 ZIP의 `THIRD_PARTY.txt`는 현재 플랫폼의 Cargo 의존성에서 자동으로 만듭니다. 별도 라이선스 파일이 없는 패키지는 `licenses/`와 `scripts/launcher_notices.py`의 버전 및 출처를 검토합니다. 자동 검사는 법률 검토를 대신하지 않습니다.
- [ ] 최종 설치 위치에서 **고급 옵션 → Steam 연결**을 열어 복사한 값을 게임 실행 옵션에 넣습니다. 게임 폴더는 변경하지 않습니다. Steam을 다시 시작한 뒤 **플레이**로 런처를 열고, **실행**으로 게임을 시작합니다. **Steam에서 런처 건너뛰기**를 켜고 다시 시험합니다. 두 경로 모두 게임을 종료한 뒤 Steam이 실행 중 표시를 해제해야 합니다.
- [ ] 새 Mac 사용자 계정에서 약관을 직접 확인하고 새 캐릭터로 플레이합니다. 게임을 완전히 껐다 켜고 이어하기, 음량, 키, 모드 설정을 확인합니다.
- [ ] Mac 전체화면에서 한글 입력 상태로 W·A·S·D를 두 번씩 눌러 네 방향으로 움직입니다. 게임 검색창에서 Caps Lock과 한영 전환으로 설정한 오른쪽 Command를 각각 시험합니다. 같은 키로 가 → rk → 가를 입력하고 검색창을 닫은 뒤 다시 이동합니다. ⌘M으로 최소화하고 Dock의 게임 아이콘을 눌러 화면과 키보드 포커스가 돌아오는지 확인합니다.
- [ ] Windows와 Linux에서도 게임 전체화면 검색창에서 한영 전환을 반복합니다. Windows는 한/영 키, Linux는 설치한 입력기의 전환 키를 사용합니다. 한글 조합 중 최소화한 뒤 작업 표시줄이나 Dock에서 복귀해 입력과 이동을 다시 확인합니다.
- [ ] **세이브 가져오기**에서 월드를 체크하고 **게임 설정 가져오기**를 눌러 설정만 바뀌는지 확인합니다. **월드 가져오기**로 복사한 뒤 게임의 **불러오기**에서 엽니다. 중복 이름, 원본 보존, 가져오기 직전으로 복원을 확인합니다.
- [ ] **고급 옵션**에서 메모리 한도를 조절하고 적용합니다. 게임 안에서 바꾼 해상도가 다음 실행에도 유지되는지 확인합니다.
- [ ] **고급 옵션 → 지금 백업**으로 보관한 뒤 월드를 진행합니다. 이전 시점으로 복원하고 다시 최신 백업으로 돌아가 캐릭터와 소지품을 확인합니다. 저장 공간 부족과 중단 시에도 원본을 확인합니다.
- [ ] 허가받은 외부 서버에서 입장, 이동, 재접속, 모드 불일치 처리를 검증합니다. 다른 주소와 포트, 네트워크 변경을 시험합니다. 완료 전에는 멀티플레이를 시험 기능으로만 알립니다.
- [ ] 배포할 커밋으로 자동 검사를 다시 실행하고 실패와 중단 사례를 확인합니다. 게임 권한과 백업 경계, 저작권 고지, 종속성별 라이선스를 검토합니다.
- [ ] 아래 절차로 비공개 항목을 만든 뒤 실제 구독본으로 실행합니다. 앱과 모드를 함께 업데이트하고 이전 버전으로 되돌리는 절차도 시험합니다.
- [ ] Mac 배포 빌드에서 Developer ID 서명과 [공증](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) 검증 및 최종 ZIP 해시 생성이 성공했는지 확인합니다. 비공개 저장소 권한이 없는 새 사용자로 다운로드, 압축 해제, 실행을 확인한 후 창작마당의 배포 안내를 갱신합니다.
- [ ] Windows와 Linux는 해당 OS에서 실제 게임과 저장, 권한 제한을 확인한 뒤 지원 목록에 추가합니다.

고급 옵션은 기본 Steam 설치본과 같은 `steamapps/common` 아래에 별도로 보관한 `ProjectZomboid-42.22` 형식의 게임 폴더를 표시합니다. 이름의 숫자는 보관할 때 붙인 버전입니다. 설치 폴더에 게임 파일이 있어야 하며, 기본 설치본은 앱을 여는 데 필요합니다. 앱 설정과 선택한 모드 경로는 `~/.zombieguard/launcher.properties`에 보관합니다.

앱은 [공개 배포 저장소](https://github.com/gunjunlee/ZombieGuard-Releases/releases)에 올립니다. 소스는 [ZombieGuard 저장소](https://github.com/gunjunlee/ZombieGuard)에 있습니다. 창작마당 설명에는 GitHub에서 검색할 이름을 적어 두었습니다. 설명 첫 줄과 ZIP 이름, 앱 버전은 `java/VERSION`에서 가져옵니다. JAR가 바뀌면 버전도 올리세요. [첫 실행 안내](PLAY.md#처음-실행할-때)를 확인하세요.

### 언어별 창작마당 설명

[한국어 원문](../workshop/description.ko.txt)을 먼저 수정하고 [영어 번역](../workshop/description.en.txt)에 같은 내용을 반영합니다. SteamCMD 업로드에는 영어 설명 한 개가 들어갑니다. 한국어는 Steam 창작마당 항목의 제목 및 설명 편집 화면에서 한국어를 선택해 따로 등록하세요. 버전이나 본문을 바꿀 때마다 아래 명령의 출력 전체를 복사하면 첫 줄에 앱 버전이 포함됩니다.

```sh
python3 scripts/workshop_meta.py --description ko
python3 scripts/workshop_meta.py --description en
```

## 2. 최초 비공개 항목 생성

아래부터는 Steam 계정으로 실제 변경이 일어납니다. [Valve 가이드](https://partner.steamgames.com/doc/features/workshop/implementation#SteamCmd)에서 SteamCMD는 테스트 용도입니다. [PZ 모딩 정책](https://projectzomboid.com/blog/modding-policy/)에 따라 배포 권한과 크레딧을 확인하세요. 앱과 실제로 사용할 안내 링크, 제목, 설명, 미리보기를 검토합니다. 스크립트는 현재 작업 트리와 이미 빌드한 JAR를 사용합니다. 검토한 커밋에서 다시 빌드하고 검사한 뒤 진행하세요.

`workshop/item_id.txt`가 `0`일 때만 새 비공개 항목을 만듭니다. 원본 ID `3619862853`은 차단합니다. 기존 SteamCMD 설치를 재사용할 수 있습니다. 아래 계정명은 본인의 Steam 로그인 이름으로 바꾸세요. 비밀번호와 Steam Guard 코드는 SteamCMD에서만 입력합니다.

```sh
STEAMCMD="$HOME/.local/share/naturaldrive42/steamcmd/steamcmd.sh"
STEAM_USER='YOUR_STEAM_LOGIN'
python3 scripts/upload_workshop.py --steamcmd "$STEAMCMD" --account "$STEAM_USER" --create-private
```

SteamCMD가 VDF에 기록한 새 ID, 실제 소유 계정과 비공개 상태를 Steam에서 확인합니다. 결과가 불분명하면 새로 만들기를 반복하지 마세요. `workshop/item_id.txt`의 `0`을 확인한 숫자 ID로 교체한 다음 아래 패키지를 만드세요. 기록하기 전에는 재준비와 정리가 차단됩니다.

```sh
python3 scripts/prepare_workshop.py
python3 scripts/workshop_meta.py --check
bash scripts/build-launcher.sh
```

구독용 ZIP에는 에이전트가 들어 있지 않습니다. 업로드한 JAR와 **바이트 단위로 동일한 파일**을 기준으로 각 OS에서 빌드하세요. 비공개 구독 후 내려받은 JAR로 `ready`와 실제 플레이를 다시 검사하세요. 창작마당의 JAR를 바꾸면 기존 앱이 차단되므로 같은 시점에 맞는 앱을 제공해야 합니다. 공개 전에는 [플랫폼 검증](../ROADMAP.md), 종속성 라이선스 고지, 코드 소유자 검토, 데스크톱 앱 서명과 macOS 공증, 다운로드 경로 및 안내 링크를 확인하세요. Mac 배포 빌드는 Apple 공증까지 진행합니다. 빌드만으로 Steam 공개 범위가 바뀌거나 GitHub에 게시되지는 않습니다.

## 3. 기존 창작마당 항목과 앱 함께 배포하기

최초 비공개 항목을 만든 다음부터 사용합니다. 해당 항목을 구독하고 Steam을 켜 두세요. 공개 배포 저장소에 쓰기 권한이 있는 계정으로 GitHub CLI에 로그인하세요. Steam 인증은 로컬 SteamCMD에서만 합니다. 창작마당 공개 범위는 바뀌지 않습니다. **비공개 항목이라도 성공하면 앱 ZIP은 공개됩니다.**

1. 검토가 끝난 커밋에서 1단계 검사를 진행하고 각 운영체제에서 `python3 scripts/prepare_workshop.py`와 `bash scripts/build-launcher.sh`를 실행하세요. 동일한 JAR를 쓰고 서명, 공증, 최종 해시 갱신 및 실기기 검증을 마치세요. Mac 서명과 공증은 빌드 때 자동으로 완료합니다. Windows 서명은 별도로 진행하세요.
2. 배포할 버전의 구독용 ZIP과 각각의 `.zip.sha256`을 한 곳에 모으세요. 아래는 Mac에서 두 플랫폼을 배포하는 예입니다. 실제 Steam 라이브러리와 검증한 파일만 지정하세요. 명령에 포함한 플랫폼만 게시됩니다.
3. 모의 실행에서 대상 ID와 버전, 전체 파일 목록을 확인하세요. 같은 버전의 릴리스는 덮어쓰지 않습니다.

```bash
ITEM=$(cat workshop/item_id.txt)
VERSION=$(cat java/VERSION)
SUB="$HOME/Library/Application Support/Steam/steamapps/workshop/content/108600/$ITEM"
ZIPS=("build/launcher/ZombieGuard-$VERSION-macos-arm64.zip" "build/launcher/ZombieGuard-$VERSION-windows-x86_64.zip")
python3 scripts/release.py --update "$ITEM" "${ZIPS[@]}"
```

실제 배포 명령은 다음과 같습니다. 2단계에서 설정한 SteamCMD 경로와 계정명을 사용합니다.

```bash
python3 scripts/release.py --update "$ITEM" --subscription "$SUB" --steamcmd "$STEAMCMD" --account "$STEAM_USER" --publish "${ZIPS[@]}"
```

보안 기준 검사 후 GitHub 초안을 만들고 모든 첨부 파일의 SHA-256을 대조합니다. 이후 SteamCMD로 기존 항목을 갱신합니다. 최대 5분 동안 로컬 구독본의 배포 파일들이 준비본과 일치하기를 기다리고 초안과 첨부 파일을 다시 확인한 뒤 공개합니다. 두 서비스의 반영 시점은 다릅니다. Steam 다운로드가 진행되는 동안 구버전 앱이 일시적으로 차단될 수 있습니다. 설명만 바뀌었다면 해당 문구가 반영됐는지 Steam에서 직접 확인하세요.

업로드 결과가 불분명하면 Steam 항목과 GitHub 초안을 먼저 확인하세요. **Steam 업데이트에 성공했고 GitHub 초안이 완전한 경우** 아래 명령으로 구독본을 다시 확인하고 공개합니다. Steam에 다시 업로드하지 않습니다. 초안이 불완전하면 공개하지 말고 누락된 파일을 먼저 확인하세요.

```bash
python3 scripts/release.py --update "$ITEM" --subscription "$SUB" --resume "${ZIPS[@]}"
```

업로드 결과, 공개 범위, 구독본 및 앱 검증이 끝난 뒤에만 아래 명령으로 준비 폴더를 정리하세요. 소스, 앱 ZIP, 구독 폴더는 유지됩니다.

```sh
python3 scripts/prepare_workshop.py --clear
```
