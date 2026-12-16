# ZombieGuard

**Steam에서 플레이를 누르면 ZombieGuard가 열립니다.** 처음 한 번만 아래 순서대로 연결하세요.

기존 월드로 시작하려면 Windows, Mac, Linux에서 **세이브 가져오기**를 누르세요. 복사가 끝나면 **실행 → 불러오기**에서 월드를 고르세요. 그다음부터는 게임에서 **이어하기**를 누르면 됩니다.

**Windows 10·11 실험 지원** · AppContainer로 오프라인 싱글플레이만 실행합니다. 멀티플레이와 CMD는 차단됩니다. 압축을 푼 폴더에서 PowerShell로 `./ZombieGuard.exe ready 2>&1 | Out-String`을 실행하세요. `ready`는 격리 준비 검사가 통과했다는 뜻입니다. 실제 게임 실행과 그래픽은 별도로 확인해야 합니다. NTFS에 설치하고 관리자 권한으로 실행하지 마세요.

Windows에서는 그래픽 드라이버를 사용하기 위해 게임과 게임 시작 검사에 일반 AppContainer를 적용합니다. 모드도 Windows가 모든 앱 패키지에 허용한 파일, 레지스트리, COM 개체에 접근할 수 있습니다. 검사기와 설치기는 더 제한적인 LPAC를 사용합니다. 게임과 시작 검사에는 Java를 불러오기 위해 `registryRead`를 허용합니다. 게임 안의 모드도 이 권한으로 Windows가 허용한 레지스트리 정보를 읽을 수 있습니다. 모드 검사기와 설치기에는 이 권한을 주지 않습니다.

Windows에서는 기본 프로필도 첫 실행 때 게임과 JVM을 복사합니다. 이 과정은 10분 이상 걸릴 수 있습니다. **파일 준비 중** 옆 숫자는 준비한 파일 수입니다. 숫자가 늘어나는 동안 런처를 열어 두세요. 완료되면 다음 실행부터 같은 사본을 재사용합니다.

Steam의 **설정 → 저장 공간**에 등록한 다른 드라이브와 외장 디스크도 자동으로 확인합니다. 앱을 열기 전에 디스크를 연결하세요. Windows에서 게임 파일을 찾지 못하면 ZIP 전체를 새 폴더에 풀고 Steam에서 게임 파일 무결성을 확인하세요.

## 처음 쓰는 경우

1. Steam에서 Project Zomboid를 설치하고 게임을 종료하세요. 창작마당에서 ZombieGuard를 구독하고 다운로드가 끝날 때까지 기다리세요. 이름이 `-local.zip`으로 끝나는 테스트용 앱은 구독이 필요 없습니다.
2. [공식 다운로드](https://github.com/gunjunlee/ZombieGuard-Releases/releases)에서 창작마당 설명 첫 줄과 버전이 같은 릴리스를 여세요. **Assets**에서 `ZombieGuard-<버전>-<운영체제>-<CPU>.zip`과 `.zip.sha256`을 받으세요. 목록이 비어 있으면 아직 배포 전입니다. 아래 **처음 실행할 때** 안내에 따라 게임 폴더 밖에 압축을 풀고 앱을 여세요.
3. 구독용 앱은 **고급 옵션** 위쪽에 **창작마당 일치**가 표시되는지 확인하세요. **파일 불일치**나 **확인 불가**가 뜨면 Steam 다운로드가 끝난 뒤 앱을 다시 열어 확인하세요. **ZombieGuard → 고급 옵션 → Steam 연결 → 복사**를 누르세요.
4. Steam 라이브러리에서 **Project Zomboid → 속성 → 일반 → 실행 옵션**을 여세요. 기존 내용은 따로 보관하고 복사한 한 줄로 바꾸세요.
5. Steam에서 **플레이**를 누르고 ZombieGuard에서 **실행**을 누르세요. 모드 허용을 묻는 창이나 게임 약관이 나오면 직접 확인하세요.

앱을 옮기면 새 위치에서 3~4단계를 반복하세요. 연결을 해제하려면 원래 실행 옵션으로 되돌리세요. 처음에 비어 있었다면 지우면 됩니다. Steam 연결 없이도 앱에서 **실행**을 누르면 같은 월드가 열립니다.

### 처음 실행할 때

공식 배포처와 ZIP의 SHA-256을 확인한 경우에만 아래 단계를 진행하세요. ZIP이 있는 폴더에서 터미널이나 PowerShell을 열고 아래 명령의 `파일명.zip`을 실제 이름으로 바꾸세요. 결과가 해당 버전의 `.sha256`에 적힌 값과 같아야 합니다. 테스트용 ZIP은 제작자가 전달한 값과 비교하세요.

- **Windows**에서 PowerShell에 `Get-FileHash ".\파일명.zip" -Algorithm SHA256`을 입력하세요. ZIP을 우클릭해 **모두 압축 풀기**를 선택하고, 풀린 폴더에서 **ZombieGuard.exe**를 두 번 클릭하세요. SmartScreen의 ‘Windows의 PC 보호’ 화면에서 인식할 수 없는 앱이라고만 나오면 파일 이름을 확인한 뒤 **추가 정보 → 실행**을 선택할 수 있습니다.
- **Mac**에서 터미널에 `shasum -a 256 "파일명.zip"`을 입력하세요. ZIP을 풀고 **ZombieGuard.app**을 **응용 프로그램**으로 옮겨 두 번 클릭하세요.
  - 개발자를 확인할 수 없다는 경고만 뜨고 앱을 신뢰한다면 **시스템 설정 → 개인정보 보호 및 보안**에서 ZombieGuard에 대한 **그래도 열기** 버튼이 표시될 때만 선택하세요. 요청 시 인증하고 **열기**를 누르세요.
  - **앱이 손상되었다는 경고가 뜨거나 버튼이 없으면 중단하세요.** 제작자에게 경고 문구와 앱 버전을 알려 주세요. 앱 서명 오류는 이 버튼으로 고칠 수 없습니다. [Apple 안내](https://support.apple.com/ko-kr/102445)
- **Linux**에서 `sha256sum "파일명.zip"`으로 확인하세요. 압축을 푼 폴더에서 터미널을 열고 `./ZombieGuard`를 실행하세요. 압축을 풀 때 실행 권한이 사라졌다면 `chmod +x ZombieGuard szb-probe szb-scan`을 먼저 실행하세요.

**해시가 다르거나 손상·악성코드 경고가 나오면 실행하지 마세요.** 실행 버튼이 없어도 운영체제의 보호 기능을 끄지 마세요. 앱 실행 경고와 런처의 ‘서명 없는 Java 모드 허용’은 별개입니다. 앱을 열기 위해 이 옵션을 켤 필요는 없습니다.

## 프로필별로 모드 설치하기

1. 홈 화면에서 **실행** 위의 프로필 이름을 누르세요. **새로 만들기**를 누르고 이름을 입력한 뒤 **가져오지 않음**으로 만들면 빈 프로필로 전환됩니다. 기존 세이브와 설정은 **기본**에 그대로 남습니다.
2. 런처의 **모드**에서 필요한 모드와 의존성을 모두 선택하고 **적용**을 누르세요. **+ 폴더 추가**로 `mod.info`가 있는 로컬 모드도 설치할 수 있습니다. 선택한 사본만 게임에 전달합니다. 새 프로필에서 구독 목록 전체를 자동으로 불러오지 않습니다.
3. **가져올 프로필**에서 원본을 선택하면 설치된 모드, 게임 버전과 메모리, 게임 사본과 설치 셸 환경, 게임과 모드 설정, 세이브를 선택할 수 있습니다. 기본 프로필에서는 런처에 고정한 모드만 복사합니다. 세이브는 직접 체크해야 복사되며 이후 따로 저장됩니다. 서명 없는 모드 허용, 실행 승인과 Steam 바로 실행은 복사하지 않습니다.
4. 기존 프로필로 돌아갈 때는 목록에서 **프로필 전환**을 누르세요. Steam에서도 마지막으로 선택한 프로필을 사용합니다. 게임이 실행 중이면 종료 후 전환하세요.

프로필마다 모드 파일을 복사하므로 추가 저장 공간이 필요합니다. 원본 변경이나 구독 해제는 사본에 반영되지 않습니다. 업데이트할 때는 해당 모드를 선택 해제해 **적용**한 뒤 다시 설치하세요. **모두 제거**는 현재 프로필의 설치 목록만 비웁니다. 설치 시 검사가 실패하면 이전 목록이 유지됩니다. **이름 변경**은 목록에서, **삭제**는 다른 프로필로 전환한 뒤 사용할 수 있습니다. 삭제하면 해당 프로필의 백업과 월드도 영구 삭제됩니다.

### 설치 셸

게임 파일을 수정하지 않고 모드나 실행 옵션만 설치한 프로필은 다음 실행 때 기존 게임 사본을 직접 사용합니다. 모드는 실행할 때마다 별도로 검사합니다. 게임 데이터를 변경한 프로필은 실행용 파일 링크를 다시 준비합니다.

이름이 있는 프로필에서 처음 설치 셸을 사용하거나 게임을 시작하면 Steam 게임의 미디어, 게임 JAR, 네이티브 라이브러리 등 필요한 파일을 따로 복사합니다. Steam 원본에 직접 설치해 둔 파일도 포함될 수 있으므로 깨끗한 설치에서 시작하세요. 프로필마다 게임 데이터 한 벌, 실제 셸 실행 중에는 임시 사본 한 벌만큼 공간을 준비하세요. Windows에서는 기본 프로필도 게임과 JVM을 한 번 복사해 재사용합니다. Steam 빌드나 게임 JAR이 바뀌면 변경된 파일만 복사합니다. 기존 세이브나 복원한 세이브는 권한 설정을 위해 처음 한 번 이전할 수 있습니다. 이후 자동 저장은 같은 폴더에 기록합니다.

ZIP을 받았다면 빈 폴더에 해당 모드만 압축 해제하세요. 예를 들어 `다운로드/ExampleMod/`에 풀었다면 그 안의 스크립트를 선택하세요. 다운로드 폴더에 스크립트를 바로 두면 다른 다운로드 파일까지 설치기에 노출될 수 있습니다.

**모드 → 설치 셸**에서 다음 중 하나를 고르세요.

- **제한 모드**는 mkdir, cp/copy, echo 등 간단한 명령만 처리합니다.
- **스크립트 또는 설치 순서 파일 실행**은 Mac과 Linux에서 Bash(`.sh`, `.command`)를 사용합니다. Windows에서는 제한 모드에서 지원하는 파일 명령만 처리합니다. `.bat`과 `.cmd` 파일을 선택해도 CMD는 실행되지 않습니다.
- **명령 직접 입력**은 Mac과 Linux에서 여러 줄을 한 번에 실행합니다. 표준 입력을 기다리는 대화형 프로그램은 지원하지 않습니다. 조회 명령만 실행하면 설치 기록을 만들지 않습니다.
- **설치 내역 및 개별 제거**에서 순서와 파일명, 스크립트 해시 앞부분을 확인하세요. 해당 단계의 파일 변경을 제외하며 이후 단계에서 같은 파일을 다시 쓴 경우 그 결과가 남습니다. 의존하는 모드가 있으면 나중에 설치한 모드부터 제거하세요.
- **게임 사본 초기화**는 셸 설치와 사본을 지웁니다. 일반 설치 모드와 세이브는 유지됩니다. 다음 실행에서 다시 복사합니다. 게임 JAR가 바뀌면 원래 버전으로 돌아가거나 초기화 후 설치하세요. 이전 런처에서 만든 셸 환경은 개별 삭제할 수 없습니다.

셸은 게임 사본에서 시작합니다. `GAME_DIR`은 일회용 게임 폴더, `MOD_DIR`은 읽기 전용 설치 패키지입니다. 게임 데이터와 설정 파일을 바꿀 수 있습니다. 기본 실행 파일, 게임 JAR 및 네이티브 라이브러리 교체, 네트워크 다운로드는 지원하지 않습니다. 파일을 `mods/이름/42`에 넣으면 일반 모드와 함께 검사합니다. 설정은 `zombieguard.args`에 `-Dzg.mod.`로 시작하는 속성을 추가하세요. 게임이 원래 읽지 않는 설정 파일이나 Steam 실행 옵션을 수정해도 JVM 실행 인자는 바뀌지 않습니다.

여러 스크립트를 하나로 설치하려면 같은 폴더에 아래와 같은 `Zombiefile.zg`를 작성해 선택하세요.

```text
FROM game
RUN setup.sh
RUN verify.sh
```

`game` 대신 `projectzomboid.jar`의 SHA-256을 적으면 다른 버전에서 설치가 거부됩니다. Windows에서는 설치 순서 파일 실행이 차단됩니다. 각 줄은 같은 작업 폴더에서 새 셸로 실행되므로 변수는 공유하지 않습니다. 최대 32개이며 한 단계가 실패하면 모두 취소됩니다. Bash는 `-e`를 사용합니다. CMD 스크립트는 오류가 나면 명시적으로 `exit /b 1` 등으로 종료하세요. OS별로 사용 가능한 도구가 다르며 Python 설치기와 별도 Java 에이전트는 지원하지 않습니다. PZO 4.7.3의 창작마당 모드를 설치해도 별도 최적화 엔진은 적용되지 않습니다. Mac에서는 Viewpoint용 MooGL 수동 설치기도 기기 확인 단계에서 차단됩니다.

## 기본 프로필에서 모드 선택하기

게임 첫 화면에서 **모드**를 누르세요. 다운로드한 구독 모드와 내 컴퓨터에 있는 모드가 표시됩니다. 켜고 싶은 모드를 고르고 돌아가세요. 선택은 다음 실행에도 유지됩니다. 끄더라도 구독은 유지됩니다.

매번 켤 모드는 ZombieGuard 앱의 **모드**에서 이름이나 창작마당 번호로 찾으세요. 체크한 뒤 **선택만 보기**로 확인하고 **적용**을 누르세요. 다른 폴더에 있는 모드는 **폴더 추가**로 고르세요. 원본 ZombieBuddy는 함께 켜지 마세요. 실행 허용 창이 나오면 믿을 수 있는 모드만 허용하세요.

## 프로필별 실행 설정

서명 없는 Java 모드는 기본으로 차단됩니다. 필요한 경우 **고급 옵션 → 서명 없는 Java 모드 허용 → 적용**을 누르세요. 다음 실행에서 출처를 아는 모드만 하나씩 승인하세요. 이 옵션을 켜도 서명이 잘못된 파일이나 서명 없이 게임 시작 전에 실행되는 모드는 차단됩니다.

Error Magnifier에서 복사를 누르면 게임 실행 중 런처의 **오류 복사**가 활성화됩니다. 런처로 전환해 내용을 확인한 뒤 **복사**를 누르세요. Windows, macOS, Linux에서 런처를 열어 둔 경우에만 사용할 수 있습니다. 최신 요청 한 건만 표시하며 32 KiB를 넘는 요청은 받지 않습니다. 게임이 보낸 텍스트에 개인 정보나 명령어가 포함될 수 있으니 공유하기 전에 확인하세요.

**고급 옵션**에서 설치된 게임 버전을 고르고 **메모리 한도**를 2~32GB 사이에서 1GB씩 조절할 수 있습니다. **기본값**을 누르면 6GB로 돌아갑니다. **적용**을 누르면 다음 실행부터 반영됩니다. 해상도와 전체 화면은 게임 안에서 변경하세요. 기본 버전은 Steam 설치 버전입니다. 다른 버전을 내려받거나 Steam 설정을 변경하지 않습니다.

항상 싱글플레이로 바로 시작하려면 **고급 옵션 → Steam에서 런처 건너뛰기 → 적용**을 선택하세요. 다시 설정하거나 세이브를 가져오려면 게임을 끄고 ZombieGuard 앱을 직접 여세요.

**게임 메뉴에서 종료하세요.** 약관 선택, 키 설정, 음량과 모드 설정이 다음 실행에도 유지됩니다.

게임이 멈췄다면 Steam에서 **중지**를 누르세요. 앱에서 시작했다면 **강제 종료**를 누르세요. 게임이 15초 동안 종료되지 않으면 강제로 닫히며 최근 진행 상황을 잃을 수 있습니다.

## Mac과 Linux에서 멀티플레이 시험하기

1. 앱에서 **멀티플레이**를 누르고 서버 IP를 입력하세요. 기본 포트는 `16261`입니다. 포트가 `16262`라면 `192.168.1.10:16262`처럼 입력하세요.
2. 게임의 서버 목록에서 같은 주소를 선택하세요. Steam 인증이 필요 없는 서버여야 하며 버전과 모드가 맞아야 합니다.
3. 다른 서버로 바꾸려면 게임을 종료한 뒤 **멀티플레이**에서 새 주소를 입력하세요. Steam 친구 초대와 방 만들기는 지원하지 않습니다.

모드도 선택한 서버로 데이터를 보낼 수 있습니다. 신뢰하는 서버와 모드만 사용하세요. 싱글플레이 월드는 **실행**으로 돌아가면 다시 보입니다.

Mac 전체화면에서는 **⌘M**으로 최소화하고 Dock의 Project Zomboid 아이콘을 눌러 돌아오세요.

## 기존 월드와 설정 가져오기

Windows에서는 `%USERPROFILE%\Zomboid`에서 읽습니다. 백업 경로의 `~`는 `%USERPROFILE%`입니다.

1. 일반 좀보이드와 ZombieGuard에서 실행한 게임을 모두 종료하세요.
2. 복사할 프로필을 고른 뒤 왼쪽 **세이브 가져오기**를 누르세요. 최근에 저장한 월드부터 표시됩니다. 여러 월드를 고르거나 **전체 선택**을 누르세요.
3. **월드 가져오기**를 누르면 복사와 백업 진행률이 표시됩니다. **완료**가 뜨면 **확인 → 실행**을 누르고 게임의 **불러오기**에서 월드를 고르세요. 이전에 쓰던 모드가 필요할 수 있습니다.

**게임 설정 가져오기**는 **세이브 가져오기**와 **고급 옵션**에 있습니다. 버튼을 누르면 교체할 설정만 백업하고 기존 좀보이드의 키 설정, 음량, 화면과 모드 옵션을 복사합니다. 월드가 선택돼 있어도 설정만 가져옵니다. 이전 상태로 돌아가려면 **고급 옵션 → 복원**을 누르세요.

불러오기에서 지도가 없다고 나오면 해당 월드에 쓰인 지도와 필수 모드가 모두 다운로드됐는지 확인하고 게임을 다시 켜세요. 지도 모드를 뺀 채로 원본에 저장하지 마세요.

원본은 그대로 남습니다. 같은 이름이 있으면 복사본에 번호가 붙습니다. 가져오기 전 상태는 자동으로 백업합니다. 서버 데이터와 모드 파일은 복사하지 않습니다.

## 백업과 복원

새 모드를 시험하기 전에 게임을 끄고 **고급 옵션 → 지금 백업**을 누르세요. 선택한 프로필의 모든 월드와 게임 설정을 함께 복사합니다. 설치한 모드 파일은 포함하지 않습니다. Steam 세이브와 서버가 보관하는 월드는 포함하지 않습니다.

**고급 옵션 → 복원**에서 날짜와 범위를 확인하세요. **설정만**은 해당 설정 파일만 되돌리고 월드는 그대로 둡니다. **월드와 설정**은 전체 백업입니다. 복원 직전 상태도 자동으로 백업하므로 잘못 골랐다면 가장 최근 백업으로 되돌릴 수 있습니다. 기본 백업은 `~/.zombieguard/backups`, 새 프로필 백업은 `~/.zombieguard/profiles/<ID>/backups`에 쌓입니다. 중요한 백업은 다른 장치에도 복사해 두세요.

## 실행이 안 될 때

- 게임과 모드를 기본 Steam 라이브러리에 설치하고 창작마당 다운로드가 끝났는지 확인하세요. 업데이트 후에는 앱 버전도 맞춰 주세요.
- ZombieGuard 앱에서 **모드 → 모드 선택 초기화**를 누르고 다시 실행하세요. 별도 설치, 재시작 또는 인터넷이 필요한 모드는 작동하지 않을 수 있습니다.
- Apple Silicon Mac에서 게임 42.23으로 시험한 버전입니다. Windows와 Linux에서 실제 플레이는 아직 확인하지 못했습니다.

## English

**Experimental Windows 10 and 11 support** · AppContainer supports offline single-player only. Multiplayer and CMD are blocked. In PowerShell, run `./ZombieGuard.exe ready 2>&1 | Out-String` from the extracted folder. A successful check covers sandbox readiness. Game startup and graphics need separate verification. Use NTFS and run as a standard user. Each profile including the default caches a private game and JVM copy. After a Steam build or game JAR change, unchanged cached files are reused. Existing or imported saves may need a one-time migration before in-place autosaves.

On Windows, the game and its startup check use a standard AppContainer for GPU access. Mods can access files, registry keys and COM objects available to all app packages. The scanner and installer use the more restrictive LPAC. The game and its startup check use `registryRead` to load Java. Mods in the game can read registry entries accessible with this capability. The mod scanner and installer do not receive it.

On Windows, each profile, including Default, copies the game and its JVM on first launch. This can take more than ten minutes. The number next to **Preparing files** counts files processed. Leave the launcher open while it increases. Later launches reuse the completed copy.

ZombieGuard checks additional libraries registered in **Steam → Settings → Storage**. Connect external drives before opening the app. On Windows, if the game files are missing, extract the entire ZIP into a new folder and verify the game files in Steam.

**Press Play in Steam to open ZombieGuard after one-time setup.** Click Play to start the game, or Import saves to bring in an existing world on Windows, Mac or Linux. Your original game saves stay separate.

Install Project Zomboid in the default Steam library and close it. Subscribe to ZombieGuard and let Steam finish downloading. A test package ending in `-local.zip` already includes the mod. Find the version from the first line of the Workshop description on the [official downloads page](https://github.com/gunjunlee/ZombieGuard-Releases/releases). If the list is empty, no release is available yet. Choose the ZIP for your OS and CPU and its checksum under **Assets**. Follow **First launch** below and extract outside the game folder. For subscription builds, check for **Workshop match** in **Advanced**. Reopen the app after Steam finishes downloading to refresh the check.

Open **ZombieGuard → Advanced → Connect Steam → Copy**. In Steam, open **Project Zomboid → Properties → General → Launch Options**. Keep a copy of your previous options, then replace them with the copied line. Press Play in Steam, then Play in ZombieGuard. Repeat after moving the app. Restore the old options to disconnect, or clear the field if it was empty. You can also play from the app without connecting Steam.

### First launch

Continue only if you trust the source and have checked the ZIP's SHA-256. Open a terminal or PowerShell in the download folder. Replace `filename.zip` with the actual name and compare the output with the matching `.sha256` file or the checksum supplied by the tester distributing the build.

- **Windows** · Run `Get-FileHash ".\filename.zip" -Algorithm SHA256` in PowerShell. Right-click the ZIP, choose **Extract All** and double-click **ZombieGuard.exe** in the extracted folder. If SmartScreen only warns about an unrecognized app, select **More info**, check the filename and choose **Run anyway**.
- **Mac** · Run `shasum -a 256 "filename.zip"`. Extract the ZIP, move **ZombieGuard.app** to **Applications** and double-click it.
  - If the only warning is an unidentified developer and you trust the app, go to **System Settings → Privacy & Security**. Choose **Open Anyway** only if it appears for ZombieGuard. Authenticate if asked and click **Open**.
  - **Stop if macOS reports damage or the button is missing.** Send the developer the exact warning and app version. This button cannot repair a broken app signature. [Apple guidance](https://support.apple.com/en-us/102445)
- **Linux** · Run `sha256sum "filename.zip"`. In the extracted folder run `./ZombieGuard`. If extraction lost execute permissions, first run `chmod +x ZombieGuard szb-probe szb-scan`.

**Stop if the checksum differs or the system reports damage or malware.** Leave system protections enabled if no exception is available. Opening the app does not require enabling unsigned Java mods.

### Separate profiles

Click the profile name above **Play**, choose **Create** and enter a new name. In the launcher, open **Mods**, select all required mods and dependencies and click **Apply**. Use **Add folder** for local mods containing `mod.info`. Only these installed copies are available to the game. Each copy uses disk space and stays fixed across Workshop updates. To update a mod, uncheck it, apply, then install it again. A failed scan leaves the last installation intact.

Use **Copy from** and check the installed mods, game version and memory, installer environment, game and mod settings or saves you want. Default supplies only launcher-pinned mods. Saves are opt-in and independent. Unsigned mod permission, execution approvals and Steam auto-start stay off. **Switch profile** changes the active profile for both the app and Steam. Quit the game first.

Profiles with only mods or launch options reuse the private game copy directly. Mods are still scanned at launch. Profiles with modified game assets rebuild the session links.

Rename profiles from the list. Switch away before deleting one. Deleting a profile permanently removes its worlds and backups. Named profiles copy game data on first play or installation. Start with a clean game. Allow room for one copy per profile and an extra temporary copy while running a native shell. On macOS and Linux the trusted bundled JVM stays shared. If the game JAR changes, switch back or reset and reinstall.

Open **Mods → Install shell**. Restricted mode handles mkdir, cp/copy and echo. Bash scripts, recipes and manual commands are available on Mac and Linux only. Windows reads supported instructions in restricted mode without running CMD. Extract each ZIP into its own empty folder, such as `Downloads/ExampleMod/`. Select the script inside it. A script placed directly in Downloads could read unrelated files there. Its entire contents become the read-only `MOD_DIR`. The working directory is a disposable `GAME_DIR`. Use **Enter commands** for a one-shot multiline session. No interactive input or downloads. Changes to game assets are supported. Keep the JVM, game JAR and native libraries intact. Only append `-Dzg.mod.*` properties to `zombieguard.args`. Mods under `mods/<name>/42` receive normal checks. Python installers and additional Java agents are unsupported. Installing the Workshop component of PZO 4.7.3 does not activate its separate optimization engine. On Mac the manual MooGL installer for Viewpoint stops at the architecture check.

Select a `.zg` recipe starting with `FROM game` or `FROM <game JAR SHA-256>`, then up to 32 lines such as `RUN setup.sh` and `RUN verify.sh`. Scripts must be siblings of the recipe. Use `.sh` or `.command` on macOS or Linux. Steps share files and run in separate shells. Bash uses `-e`. Failure discards the whole recipe. **Installation history and removal** removes one set of changes. Later writes to the same files remain. Remove dependent scripts first. **Reset game copy** clears all script changes including legacy installations and rebuilds on next launch. Regular mods and saves stay.

### Default profile

Choose **Mods** on the game’s main menu. Downloaded subscriptions and local mods appear there. Enable the ones you want and go back. The game remembers your choices. Turning a mod off keeps your subscription.

To keep a mod on at every launch, open **Mods** in ZombieGuard. Search by name or Workshop number. Check the mods, review them with **Selected only**, then click **Apply**. Use **Add folder** for mods in other locations. Do not enable the original ZombieBuddy alongside this app. You may need to approve mods again each time. Unsigned Java mods are blocked by default. To review them, choose **Advanced → Allow unsigned Java mods → Apply**. Approve only mods you trust at the next launch. Invalid signatures and unsigned preloads remain blocked. If a mod prevents startup, use **Mods → Clear mod selection** in the app.

On Windows, macOS and Linux, keep the launcher open. Click copy in Error Magnifier, switch to ZombieGuard and choose **Copy error**. Review the text before clicking **Copy**. The launcher retains only the last request during play and ignores requests over 32 KiB. Check for private information or commands before sharing.

### Launch and save settings

**Advanced** lists installed versions. Drag **Memory limit** to select 2–32 GB in 1 GB steps. **Reset** returns it to 6 GB. Click **Apply** to use the new limit next launch. Change resolution and fullscreen in the game. Quit from the game menu to keep your settings, including your choice about the game terms. Back up `~/.zombieguard/profile` with the game closed before trying new mods.

If the game freezes, choose **Stop** in Steam or **Force quit** in the app you started it from. After 15 seconds the app forces the game to close. Unsaved progress may be lost.

On Mac, press **⌘M** to minimize in fullscreen. Click Project Zomboid in the Dock to return.

To go straight to solo play, select **Advanced → Skip launcher in Steam → Apply**. Quit the game and open the ZombieGuard app directly to change this setting or import a save.

**Import settings** in **Advanced** or **Import saves** backs up only the settings it replaces and copies your existing controls, volume, display and mod options. Even if worlds are checked, this button only imports settings. Close the game first. You can undo the change with **Advanced → Restore**.

To bring in worlds, close both games and choose **Import saves** on the left. Worlds are listed newest first. Pick one or more single-player worlds or choose **Select all**. Click **Import worlds** to see copying and backup progress. When it says **Done**, choose **OK → Play**, then **Load** in the game. You may need the same mods. Originals stay untouched. Duplicate worlds get a number. Your current data is backed up automatically. Server data and mod files stay separate. If a map is missing, check that Steam finished downloading the map and its required mods, then restart the game. Avoid saving over a world with its maps removed.

Close the game and choose **Advanced → Back up now** before trying new mods. **Restore** lists dates and scopes. **Settings only** leaves all worlds untouched. **Worlds and settings** restores both. Each restore first backs up the affected data. Installed mods remain unchanged. Backups stay in `~/.zombieguard/backups` for Default or `~/.zombieguard/profiles/<ID>/backups` for named profiles. Copy important backups to a separate device.

**Multiplayer** is experimental on macOS and Linux only. Enter a compatible non-Steam server's IPv4 address in the app, then choose it in the game's server list. The default port is `16261`. For `16262`, enter e.g. `192.168.1.10:16262`. Restart the game to switch servers. Match the server's version and mods. Mods can send data to the chosen server. Solo worlds are available through **Play** only. Hosting and Steam invites are unavailable.

Tested with 42.23 on Apple Silicon. Windows and Linux gameplay is unverified. Based on ZombieBuddy by Zed and contributors. Java mods are unofficial and unsupported by The Indie Stone.
