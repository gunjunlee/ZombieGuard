# ZombieGuard

**Steam에서 플레이를 누르면 ZombieGuard가 열립니다.** 처음 한 번만 아래 순서대로 연결하세요.

기존 월드로 시작하려면 Mac과 Linux에서 **세이브 가져오기**를 누르세요. 복사가 끝나면 **실행 → 불러오기**에서 월드를 고르세요. 그다음부터는 게임에서 **이어하기**를 누르면 됩니다.

## 처음 쓰는 경우

1. Steam에서 Project Zomboid를 설치하고 게임을 종료하세요. 창작마당에서 ZombieGuard를 구독하고 다운로드가 끝날 때까지 기다리세요. 이름이 `-local.zip`으로 끝나는 테스트용 앱은 구독이 필요 없습니다.
2. 같은 버전의 앱을 게임 폴더 밖에 모두 풀고 계속 사용할 위치에 두세요. 운영체제에서 보안 경고가 나오면 실행을 중단하세요.
3. **ZombieGuard → 고급 옵션 → Steam 연결 → 복사**를 누르세요.
4. Steam 라이브러리에서 **Project Zomboid → 속성 → 일반 → 실행 옵션**을 여세요. 기존 내용은 따로 보관하고 복사한 한 줄로 바꾸세요.
5. Steam에서 **플레이**를 누르고 ZombieGuard에서 **실행**을 누르세요. 모드 허용을 묻는 창이나 게임 약관이 나오면 직접 확인하세요.

앱을 옮기면 새 위치에서 3~4단계를 반복하세요. 연결을 해제하려면 원래 실행 옵션으로 되돌리세요. 처음에 비어 있었다면 지우면 됩니다. Steam 연결 없이도 앱에서 **실행**을 누르면 같은 월드가 열립니다.

게임 첫 화면에서 **모드**를 누르세요. 다운로드한 구독 모드와 내 컴퓨터에 있는 모드가 표시됩니다. 켜고 싶은 모드를 고르고 돌아가세요. 선택은 다음 실행에도 유지됩니다. 끄더라도 구독은 유지됩니다.

매번 켤 모드는 ZombieGuard 앱의 **모드**에서 이름이나 창작마당 번호로 찾으세요. 체크한 뒤 **선택만 보기**로 확인하고 **적용**을 누르세요. 다른 폴더에 있는 모드는 **폴더 추가**로 고르세요. 원본 ZombieBuddy는 함께 켜지 마세요. 실행 허용 창이 나오면 믿을 수 있는 모드만 허용하세요.

서명 없는 Java 모드는 기본으로 차단됩니다. 필요한 경우 **고급 옵션 → 서명 없는 Java 모드 허용 → 적용**을 누르세요. 다음 실행에서 출처를 아는 모드만 하나씩 승인하세요. 이 옵션을 켜도 서명이 잘못된 파일이나 서명 없이 게임 시작 전에 실행되는 모드는 차단됩니다.

**고급 옵션**에서 설치된 게임 버전을 고르고 **메모리 한도**를 2~32GB 사이에서 1GB씩 조절할 수 있습니다. **기본값**을 누르면 6GB로 돌아갑니다. **적용**을 누르면 다음 실행부터 반영됩니다. 해상도와 전체 화면은 게임 안에서 변경하세요. 기본 버전은 Steam 설치 버전입니다. 다른 버전을 내려받거나 Steam 설정을 변경하지 않습니다.

항상 싱글플레이로 바로 시작하려면 **고급 옵션 → Steam에서 런처 건너뛰기 → 적용**을 선택하세요. 다시 설정하거나 세이브를 가져오려면 게임을 끄고 ZombieGuard 앱을 직접 여세요.

**게임 메뉴에서 종료하세요.** 약관 선택, 키 설정, 음량과 모드 설정이 다음 실행에도 유지됩니다.

게임이 멈췄다면 Steam에서 **중지**를 누르세요. 앱에서 시작했다면 **강제 종료**를 누르세요. 게임이 15초 동안 종료되지 않으면 강제로 닫히며 최근 진행 상황을 잃을 수 있습니다.

## 멀티플레이 시험하기

1. 앱에서 **멀티플레이**를 누르고 서버 IP를 입력하세요. 기본 포트는 `16261`입니다. 포트가 `16262`라면 `192.168.1.10:16262`처럼 입력하세요.
2. 게임의 서버 목록에서 같은 주소를 선택하세요. Steam 인증이 필요 없는 서버여야 하며 버전과 모드가 맞아야 합니다.
3. 다른 서버로 바꾸려면 게임을 종료한 뒤 **멀티플레이**에서 새 주소를 입력하세요. Steam 친구 초대와 방 만들기는 지원하지 않습니다.

모드도 선택한 서버로 데이터를 보낼 수 있습니다. 신뢰하는 서버와 모드만 사용하세요. 싱글플레이 월드는 **실행**으로 돌아가면 다시 보입니다.

Mac 전체화면에서는 **⌘M**으로 최소화하고 Dock의 Project Zomboid 아이콘을 눌러 돌아오세요.

## 기존 월드와 설정 가져오기

1. 일반 좀보이드와 ZombieGuard에서 실행한 게임을 모두 종료하세요.
2. Mac 또는 Linux에서 왼쪽 **세이브 가져오기**를 누르세요. 최근에 저장한 월드부터 표시됩니다. 여러 월드를 고르거나 **전체 선택**을 누르세요.
3. **월드 가져오기**를 누르면 복사와 백업 진행률이 표시됩니다. **완료**가 뜨면 **확인 → 실행**을 누르고 게임의 **불러오기**에서 월드를 고르세요. 이전에 쓰던 모드가 필요할 수 있습니다.

**게임 설정 가져오기**는 **세이브 가져오기**와 **고급 옵션**에 있습니다. 버튼을 누르면 현재 상태를 바로 백업하고 기존 좀보이드의 키 설정, 음량, 화면과 모드 옵션을 복사합니다. 월드가 선택돼 있어도 설정만 가져옵니다. 이전 상태로 돌아가려면 **고급 옵션 → 복원**을 누르세요.

불러오기에서 지도가 없다고 나오면 해당 월드에 쓰인 지도와 필수 모드가 모두 다운로드됐는지 확인하고 게임을 다시 켜세요. 지도 모드를 뺀 채로 원본에 저장하지 마세요.

원본은 그대로 남습니다. 같은 이름이 있으면 복사본에 번호가 붙습니다. 가져오기 전 상태는 자동으로 백업합니다. 서버 데이터와 모드 파일은 복사하지 않습니다.

## 백업과 복원

새 모드를 시험하기 전에 게임을 끄고 **고급 옵션 → 지금 백업**을 누르세요. Mac과 Linux에서 ZombieGuard에 저장된 모든 월드와 게임 설정을 함께 복사합니다. Steam 세이브와 서버가 보관하는 월드는 포함하지 않습니다.

**고급 옵션 → 복원**에서 날짜를 고르세요. 복원 직전 상태도 자동으로 백업하므로 잘못 골랐다면 가장 최근 백업으로 되돌릴 수 있습니다. 백업은 이 컴퓨터의 `~/.zombieguard/backups`에 쌓입니다. 중요한 백업은 다른 장치에도 복사해 두세요.

## 실행이 안 될 때

- 게임과 모드를 기본 Steam 라이브러리에 설치하고 창작마당 다운로드가 끝났는지 확인하세요. 업데이트 후에는 앱 버전도 맞춰 주세요.
- ZombieGuard 앱에서 **모드 → 모드 선택 초기화**를 누르고 다시 실행하세요. 별도 설치, 재시작 또는 인터넷이 필요한 모드는 작동하지 않을 수 있습니다.
- Apple Silicon Mac에서 게임 42.23으로 시험한 버전입니다. Windows와 Linux에서 실제 플레이는 아직 확인하지 못했습니다.

## English

**Press Play in Steam to open ZombieGuard after one-time setup.** Click Play to start the game, or Import saves to bring in an existing world on Mac or Linux. Your original game saves stay separate.

Install Project Zomboid in the default Steam library and close it. Subscribe to ZombieGuard and let Steam finish downloading. A test package ending in `-local.zip` already includes the mod. Extract the whole package to a permanent location outside the game folder. Respect any system security warnings.

Open **ZombieGuard → Advanced → Connect Steam → Copy**. In Steam, open **Project Zomboid → Properties → General → Launch Options**. Keep a copy of your previous options, then replace them with the copied line. Press Play in Steam, then Play in ZombieGuard. Repeat after moving the app. Restore the old options to disconnect, or clear the field if it was empty. You can also play from the app without connecting Steam.

Choose **Mods** on the game’s main menu. Downloaded subscriptions and local mods appear there. Enable the ones you want and go back. The game remembers your choices. Turning a mod off keeps your subscription.

To keep a mod on at every launch, open **Mods** in ZombieGuard. Search by name or Workshop number. Check the mods, review them with **Selected only**, then click **Apply**. Use **Add folder** for mods in other locations. Do not enable the original ZombieBuddy alongside this app. You may need to approve mods again each time. Unsigned Java mods are blocked by default. To review them, choose **Advanced → Allow unsigned Java mods → Apply**. Approve only mods you trust at the next launch. Invalid signatures and unsigned preloads remain blocked. If a mod prevents startup, use **Mods → Clear mod selection** in the app.

**Advanced** lists installed versions. Drag **Memory limit** to select 2–32 GB in 1 GB steps. **Reset** returns it to 6 GB. Click **Apply** to use the new limit next launch. Change resolution and fullscreen in the game. Quit from the game menu to keep your settings, including your choice about the game terms. Back up `~/.zombieguard/profile` with the game closed before trying new mods.

If the game freezes, choose **Stop** in Steam or **Force quit** in the app you started it from. After 15 seconds the app forces the game to close. Unsaved progress may be lost.

On Mac, press **⌘M** to minimize in fullscreen. Click Project Zomboid in the Dock to return.

To go straight to solo play, select **Advanced → Skip launcher in Steam → Apply**. Quit the game and open the ZombieGuard app directly to change this setting or import a save.

On Mac and Linux, **Import settings** in **Advanced** or **Import saves** immediately backs up your data and copies your existing controls, volume, display and mod options. Even if worlds are checked, this button only imports settings. Close the game first. You can undo the change with **Advanced → Restore**.

To bring in worlds, close both games and choose **Import saves** on the left. Worlds are listed newest first. Pick one or more single-player worlds or choose **Select all**. Click **Import worlds** to see copying and backup progress. When it says **Done**, choose **OK → Play**, then **Load** in the game. You may need the same mods. Originals stay untouched. Duplicate worlds get a number. Your current data is backed up automatically. Server data and mod files stay separate. If a map is missing, check that Steam finished downloading the map and its required mods, then restart the game. Avoid saving over a world with its maps removed.

On Mac and Linux, close the game and choose **Advanced → Back up now** before trying new mods. **Restore** lets you pick a date. It restores all local ZombieGuard worlds and game settings together and keeps a new backup of the previous state. Backups stay in `~/.zombieguard/backups` until you remove them. Copy important backups to a separate device.

**Multiplayer** is experimental. Enter a compatible non-Steam server's IPv4 address in the app, then choose it in the game's server list. The default port is `16261`. For `16262`, enter e.g. `192.168.1.10:16262`. Restart the game to switch servers. Match the server's version and mods. Mods can send data to the chosen server. Solo worlds are available through **Play** only. Hosting and Steam invites are unavailable.

Tested with 42.23 on Apple Silicon. Windows and Linux gameplay is unverified. Based on ZombieBuddy by Zed and contributors. Java mods are unofficial and unsupported by The Indie Stone.
