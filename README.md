# WarmSheet

> **WarmSheet — Standalone Analog Contact Sheet Studio**

[![Version](https://img.shields.io/badge/version-0.2.4-c88a4b?style=flat-square)](./CHANGELOG.md)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows-2a2a2e?style=flat-square)](#개발--빌드-방법)
[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white)](https://v2.tauri.app/)
[![Rust](https://img.shields.io/badge/Rust-stable-ce422b?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![React](https://img.shields.io/badge/React%2018-TypeScript-3178C6?style=flat-square&logo=typescript&logoColor=white)](https://react.dev/)
[![WebGL](https://img.shields.io/badge/WebGL-Optical%20Loupe-990000?style=flat-square)](#high-speed-scan-import--studio-editing)
[![SQLite](https://img.shields.io/badge/SQLite-rusqlite%20bundled-003B57?style=flat-square&logo=sqlite&logoColor=white)](#wcat-package-catalog--archive-stats)

<p align="center">
  <img src="./public/readme-banner.jpg" alt="WarmSheet — Standalone Analog Contact Sheet Studio" width="840" />
</p>

**WarmSheet**는 아날로그 필름 스캔 이미지를 실제 암실 밀착 시트(Contact Sheet)의 물리 규격 그대로 렌더링·검수·아카이빙·고해상도 출력할 수 있는 **크로스플랫폼(macOS / Windows) 네이티브 데스크톱 스튜디오 앱**입니다.

### 핵심 기술 스택 (Core Stack)

| 영역 | 기술 구성 |
| :--- | :--- |
| **Desktop Shell & Backend** | **Tauri v2**, **Rust** (`tiny-skia`, `image`, `ab_glyph`, `pdf-writer`, `rayon`, `axum`) |
| **Frontend UI & Loupe** | **React 18**, **TypeScript**, **Vite 6**, **WebGL** (광학 루뻬 셰이더) |
| **Catalog Database** | **SQLite** (`rusqlite` bundled) 기반 `.wcat` 패키지 카탈로그 |

---

## 주요 기능 (Key Features)

### Authentic Film Rendering & 43 Built-in Presets
- **실물 물리 비율 규격:** ISO 1007 135 포맷(35mm `36×24mm` 및 XPan `65×24mm`)과 ISO 732 120 중형 포맷(`6×4.5`, `6×6`, `6×7`, `6×9`, `6×12`, `6×17`, 파노라마 `P27 22×56mm` 및 90° CCW 네이티브 세로 스트립 `P27 CCW 56×22mm`)의 프레임·퍼포레이션·래빗 간격을 실물 치수 비율로 재현합니다.
- **정밀 필름 엣지 마킹:** 2트랙 콤(Comb) DX 바코드, 시네마 Keykode, 프레임 번호 및 스톡 레터링을 정교하게 렌더링합니다.
- **43종 내장 필름 프리셋 + 커스텀 JSON:** Kodak, Fujifilm, Ilford, Cinestill, Fomapan 등 43종 내장 프리셋을 제공하며 사용자 정의 JSON 프리셋을 추가할 수 있습니다.
- **스마트 스트립 레이아웃 & 뒤쪽부터 필름 스트립 커팅 (`Strip Cut Anchor: START / END` · 첫 줄 우측 정렬):** 스캔 수량에 맞춘 `AUTO` 컷 수 자동 계산과 끊긴(Truncated) 스트립 렌더링을 지원하며, `END` 모드를 선택하면 뒤쪽부터 6컷·5컷 단위로 커팅하고 남은 첫 줄 스트립을 우측 끝선에 자동 정렬합니다(프리뷰 & 고해상도 내보내기 1:1 일치).
- **Optical Contact Print Leader / Tail Burn 리베이트 블리드 (`AUTO / OFF / MANUAL`):** 롤의 첫 컷 좌측 또는 마지막 컷 우측의 빛샘(탄 구간)을 자동 감지해 위·아래 리베이트와 외곽 테두리까지 암실 밀착인화 톤과 웜 할레이션으로 자연스럽게 연결합니다.
- **다크룸 & 라이트박스 서페이스:** Darkroom Contact Print, Film Base, E-6 5000K 라이트박스 모드를 제공하며 Darkroom Fiber Matte Paper 및 아크릴 라이트박스 텍스처를 화면 프리뷰와 고해상도 내보내기에서 1:1로 구현합니다.

### High-Speed Scan Import & Studio Editing
- **대용량 스캔 고속 병렬 임포트:** JPEG, PNG, WebP, BMP는 물론 **400MB+ 대용량 16-bit TIFF** 파일까지 `Limits::no_limits()`와 macOS `sips` 디코딩 폴백, 안정적인 메모리 제어를 통해 빠르고 안전하게 불러옵니다.
- **5버튼 스튜디오 툴바:** `SELECT (V)` · `CROP (C)` · `PICK (P)` · `REJECT (X)` · `NOTE (T)`로 키보드 중심의 빠른 셀렉트 워크플로우를 제공합니다.
- **WebGL 2×~8× 광학 루뻬 (Optical Loupe):** 사용자 지정 단축키로 즉시 호출하며 `OPTICAL` / `FLAT` 모드 전환, 멀티프레임 컷 경계 심리스 프리뷰, 루뻬 활성화 상태에서의 즉시 `P` / `X` 마킹을 지원합니다.
- **손그림 그리스 펜슬 마커 & 노트:** 실제 암실 차이나 마커 느낌의 `PICK ○` / `REJECT ✕` 스트로크와 오른손 기울기 마커 노트를 프레임 위에 기록합니다.
- **컷 우클릭 컨텍스트 메뉴:** Finder / 파일 탐색기 원본 위치 열기, 시스템에 설치된 외부 편집기(Adobe Photoshop, Lightroom, Capture One 등) 자동 감지 및 실행, 누락된 원본 스캔 재연결을 지원합니다.

### Smart Roll Metadata & Cut Overrides
- **다중 롤 메타데이터 칩:** 한 롤 내 여러 촬영일, 카메라 바디, 렌즈를 칩 형태로 관리하고 날짜별 촬영 장소 및 촬영 내용을 체계적으로 기록합니다.
- **롤 기본값(`DEF`) 상속 & 컷 오버라이드:** 롤 기본 설정을 상속하면서 특정 컷에만 적용하는 `ONLY THIS`와 해당 컷 이후 일괄 적용하는 `FROM HERE →` 오버라이드를 지원합니다.
- **시각적 변화 표시 마커:** 메타데이터 변경 지점을 자동 감지해 표시하는 스마트 디프 자동 분할선(`↱`), 수동 구간 분리 `SPLIT |`, 단발성 변경을 표시하는 단발 예외 틱(`↓`)을 스트립 위에 직관적으로 표기합니다.

### `.wcat` Package Catalog & Archive Stats
- **`.wcat` 단일 패키지 카탈로그 & macOS 확장자 자동 숨김:** SQLite 기반 카탈로그와 썸네일/시트 데이터를 macOS에서는 Finder 더블클릭으로 열리는 단일 `.wcat` 패키지로, Windows/Linux에서는 일반 디렉토리 구조로 완벽 호환되게 관리합니다. macOS에서 `.wcat` 패키지를 생성하거나 열 때 Foundation `NSURLExtensionHiddenKey`를 적용해 Finder 확장자를 자동으로 숨깁니다.
- **Lightroom 스타일 다중 카탈로그 스위처:** 최근 카탈로그 전환, 신규 카탈로그 생성 및 유실 카탈로그 복구 런처를 제공합니다.
- **아카이브 캘린더 뷰:** `YEAR` / `MONTH` / `GRID` 모드로 촬영 롤과 밀착 시트를 시간순으로 탐색합니다.
- **실시간 `ARCHIVE STATS` 통계 인스펙터:** 총 롤/컷 수, Keep Rate, 월별 촬영 리듬(Monthly Rhythm) 스파크바, Top 필름·카메라·렌즈·현상소·장소 통계를 실시간 집계하며 항목 클릭 즉시 필터링합니다.

### Archival Export & Warmscan Live Receiver
- **멀티스레드 고해상도 내보내기:** Rust 기반 병렬 렌더링으로 고속 무손실 **PNG**, **JPEG**, **Archival PDF** 출력을 지원하며 `Web 2400` / `Print 300 DPI` / `Archival 600 DPI` 프리셋과 실시간 진행률(Progress)을 제공합니다.
- **Warmscan 라이브 수신 안정화 & Deep Link:** 내장 로컬 HTTP 서버(`127.0.0.1:47891`)로 `session_id` 기반 재연결 보호, 128MB Body 한도 상향, 대용량 파일 쓰기 경합 재시도 및 중복 컷 자동 무시 처리를 통해 Warmscan 스캔 결과를 안정적으로 실시간 수신하며, `warmsheet://import` Deep Link 및 CLI `--import` 연동을 지원합니다.

---

## 개발 & 빌드 방법

### 사전 요구사항 (Prerequisites)
- **Node.js 20+** (npm 포함)
- **Rust stable** (`rustup` / `cargo`)
- **OS별 네이티브 툴체인:**
  - **macOS:** Xcode Command Line Tools (`xcode-select --install`)
  - **Windows:** Visual Studio Build Tools (MSVC C++ 워크로드) + Microsoft Edge WebView2

### 실행 및 빌드 명령어

```bash
# 1. 프론트엔드 의존성 설치
npm install

# 2. Tauri 데스크톱 개발 서버 실행 (Vite + Rust 핫 리로드)
npm run tauri dev

# 3. 프론트엔드 TypeScript 검사 및 프로덕션 번들 빌드
npm run build

# 4. Rust 백엔드 단위 테스트 실행
cd src-tauri && cargo test

# 5. 플랫폼 프로덕션 인스톨러 / 앱 번들 빌드
npm run tauri build

# (선택) macOS .app 번들만 디버그 모드로 빠르게 빌드
npx tauri build --debug --bundles app
```

---

## CI / Windows Artifact 수동 빌드

[`.github/workflows/windows-artifact.yml`](./.github/workflows/windows-artifact.yml) 워크플로우가 Windows 빌드와 테스트를 지원합니다.

- **트리거:** GitHub Actions 탭에서의 수동 실행(`workflow_dispatch`) 전용
- **실행 환경:** `windows-latest` (Node.js 24 + Rust stable + Actions v6)
- **수행 단계:**
  1. `npm ci`로 프론트엔드 의존성 설치
  2. `src-tauri`에서 Rust 단위 테스트(`cargo test`) 실행
  3. `npx tauri build --bundles nsis`로 Windows 네이티브 빌드 수행
  4. Actions Artifacts **`warmsheet-windows-exe`** 업로드 (**14일간 보관**)
     - `WarmSheet-standalone.exe` (단독 실행 파일)
     - NSIS 설치 파일 (`*.exe`)

---

## 사용자 매뉴얼 (User Manual)

WarmSheet는 외부 네트워크 없이도 동작하는 **오프라인/웹 겸용 단일 HTML 사용자 매뉴얼**([`public/manual.html`](./public/manual.html))을 포함합니다.

- **앱 내 열기:** 상단 메뉴바 **`Help → WarmSheet Manual`** 또는 단축키 **`F1`** / **`?`**
- **브라우저 & 웹 배포:** `public/manual.html` 파일을 로컬 브라우저에서 직접 열거나, GitHub Pages 등에 단일 정적 페이지로 그대로 배포할 수 있습니다.

---

## 프로젝트 구조 (Project Structure)

```text
warmsheet/
├── .github/
│   └── workflows/
│       └── windows-artifact.yml    # Windows 테스트 · NSIS/Standalone EXE 수동 빌드 CI
├── public/
│   ├── manual.html                 # 오프라인/웹 겸용 단일 HTML 사용자 매뉴얼
│   ├── readme-banner.jpg           # README 히어로 배너 (35mm 스프로킷 타이포그래피)
│   └── splash-bg.jpg               # 다크룸 브랜드 스플래시 배경 이미지
├── src/                            # React + TypeScript 프론트엔드
│   ├── App.tsx                     # 메인 스튜디오 레이아웃 · 상태 관리 · 단축키/모달 오케스트레이션
│   ├── api.ts                      # Tauri invoke / 이벤트 브리지
│   ├── types.ts                    # 시트 · 컷 · 카탈로그 · 프리셋 TypeScript 모델
│   ├── styles.css                  # Warm Lab Charcoal 1px 헤어라인 디자인 시스템
│   └── components/
│       ├── TopBar.tsx              # 상단 툴바 · 카탈로그/뷰 전환 · 내보내기 액션
│       ├── FilmStrip.tsx           # ISO 135/120 스트립 캔버스 · 엣지 마킹 · 분할선 렌더링
│       ├── LoupeOverlay.tsx        # WebGL 2×~8× 광학 루뻬 오버레이
│       ├── GreasePencilOverlay.tsx # 손그림 PICK/REJECT 마커 & 기울기 노트 렌더링
│       ├── CutFloatingRibbon.tsx   # SELECT 모드 컷 오버라이드 플로팅 리본
│       ├── FrameContextMenu.tsx    # 컷 우클릭 메뉴 (Finder · 외부 편집기 · 원본 재연결)
│       ├── Inspector.tsx           # 롤 메타데이터 · 프리셋 · 서페이스 · 내보내기 인스펙터
│       ├── CatalogView.tsx         # YEAR / MONTH / GRID 카탈로그 캘린더 뷰
│       ├── CatalogStatsPanel.tsx   # 실시간 ARCHIVE STATS 통계 인스펙터
│       ├── SplashScreen.tsx        # 다크룸 스플래시 · 첫 실행/카탈로그 유실 런처
│       └── ManualModal.tsx         # 앱 내 오프라인 매뉴얼 뷰어 모달
├── src-tauri/                      # Tauri v2 + Rust 네이티브 백엔드
│   ├── Cargo.toml                  # Rust 크레이트 의존성 및 프로파일 설정
│   ├── tauri.conf.json             # Tauri 윈도우 · 번들 · Deep Link(`warmsheet://`) 설정
│   ├── Info.plist                  # macOS `.wcat` 패키지 UTI 및 문서 연결 정의
│   └── src/
│       ├── lib.rs                  # Tauri 앱 부트스트랩 · 네이티브 메뉴바 · 윈도우 라이프사이클
│       ├── commands.rs             # 프론트엔드 연동 Tauri IPC 커맨드
│       ├── model.rs                # 시트/롤/컷 데이터 스키마 및 직렬화
│       ├── presets.rs              # 43종 내장 필름 프리셋 및 커스텀 JSON 로더
│       ├── assets.rs               # 고속 병렬 이미지 임포트 · 16-bit TIFF/`sips` 디코딩 · 썸네일 캐시
│       ├── catalog.rs              # `.wcat` SQLite 카탈로그 CRUD · 통계 집계 · 경로 재해석
│       ├── exporter.rs             # 멀티스레드 고해상도 PNG / JPEG / Archival PDF 렌더러
│       └── server.rs               # Warmscan 라이브 수신 로컬 HTTP 서버 (`127.0.0.1:47891`)
├── package.json
└── vite.config.ts
```

---

## 변경 이력 (Changelog)

릴리스별 상세 변경 사항은 [CHANGELOG.md](./CHANGELOG.md)를 참고하세요.

---

## 면책 및 무보증 (Disclaimer / AS-IS)

WarmSheet는 개발자가 여가 시간을 활용해 만든 개인 프로젝트입니다. 본 소프트웨어는 명시적이거나 묵시적인 어떠한 보증도 없이 **있는 그대로(AS-IS)** 제공됩니다.

- 본 프로그램의 사용으로 인해 발생하는 데이터 손실, 파일 손상, 카탈로그 오류 및 기타 직·간접적인 손해에 대해 제작자는 책임을 지지 않습니다.
- 중요한 필름 스캔 원본과 `.wcat` 카탈로그 데이터는 반드시 별도로 백업한 상태에서 사용해 주세요.
- 버그 수정, 기능 추가 및 유지보수는 제작자의 여건에 따라 비정기적으로 진행될 수 있습니다.
