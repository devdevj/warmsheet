# Changelog

All notable changes to **WarmSheet** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.4] - 2027-01-02

### Added

- **120 중형 파노라마 `P27 CCW (56×22mm · 7×4)` 네이티브 세로 스트립 포맷 지원:** 가로 파노라마(`56×22mm`)로 90° 반시계방향 회전 스캔한 P27 롤을 정방향으로 검수·출력할 수 있는 `120_p27_ccw` 포맷(Warmscan API alias `p27_ccw`·`120_56x22`, 카탈로그 및 인스펙터 연동)을 추가. 4개 세로 120 스트립이 좌→우로 배치되고 각 스트립 내부에 7컷이 아래→위(`#1` 좌하단 → `#27/#28` 우상단)로 쌓이는 네이티브 세로 레이아웃으로 구현하여 CROP 팬/줌, WebGL 루뻬, 그리스 펜슬(`○`/`✕`), 프레임 메모, 우클릭 메뉴가 정방향 화면 좌표계 그대로 동작.
- **세로 스트립 전용 120 리베이트·번 블리드·커팅 정렬·마킹 1:1 Export 동기화:** 좌측(2컷 스팬 필름명·배치번호) 및 우측(`▴ 1`~`▴ 27`·사이 삼각형) 90° CCW 리베이트 무손실 회전 렌더링, `START`(마지막 짧은 스트립 하단 정렬) / `END`(첫 짧은 스트립 상단 정렬) 스트립 앵커, 하단 리더·상단 테일 자동 감지 및 세로 광학 번 블리드, 프레임 사이 수평 분할선(`split`) 및 좌측 틱(`tick`) 마킹, `ANALOG FEEL` Analytical AA 기울기 합성을 프리뷰와 Rust PNG/JPEG/PDF 익스포터 간 1:1 일치화.

## [0.2.3] - 2027-01-01

### Added

- **120 중형 세로 파노라마 `P27 (22×56mm · 7×4)` 포맷 지원:** 120 필름으로 27컷 세로 파노라마를 촬영하는 `120_p27` 포맷(기본 `7×4` 레이아웃, 퀵 프리셋 `27`·`28`컷, Warmscan API alias `p27`·`120_22x56` 및 카탈로그 연동)을 프리뷰, 고해상도 Export, WebGL 루뻬 전반에 추가.
- **좁은 120 프레임(`frame_w < 34mm`) 2컷 스팬 상단 리베이트 렌더링:** `P27`의 22mm 폭에서도 필름명과 배치 번호가 겹치지 않도록 실제 120 필름 물리 인쇄 주기에 맞춰 2컷 단위 스팬(및 홀수 마지막 컷 단독 처리)으로 상단 리베이트를 렌더링하고 하단 `▸ 1`~`▸ 27` 마킹을 프리뷰와 Export 간 1:1 동기화.

## [0.2.2] - 2026-12-28

### Fixed

- **`ANALOG FEEL` 기울어진 필름 스트립 Export 계단/도트(Aliasing) 현상 수정:** 미세 회전(`0.10°~0.28°`)된 필름 스트립 합성 시 `tiny-skia` Analytical Anti-Aliasing 경로(`PathBuilder::from_rect` + `anti_alias: true`)와 `FilterQuality::Bicubic` 패턴 셰이더를 적용하여 4개 외곽 경사면의 1px 단차(stair-stepping)를 제거하고 내부 스프로킷·프레임·리베이트 리샘플링 품질을 향상.
- **회전 스트립 유리 밀착 및 절단 엣지 하이라이트 보정:** 회전 상태에서 상·하단 유리 밀착 하이라이트와 짧은(Truncated) 스트립 수직 절단 엣지 하이라이트를 안티앨리어싱 처리(`fill_rect_aa`, 두께·투명도 미세 보정)하여 완만한 경사에서의 1px 도트 점멸 현상을 제거.

## [0.2.1] - 2026-12-27

### Improved

- **로컬 타임존 날짜 & 카탈로그 `START DATE` 통계 일치화:** UTC 기반 날짜 계산을 로컬 타임존(`formatLocalIsoDate`)으로 통일하고, `START DATE` 기준일을 시간순 최소 촬영일로 일원화하여 `YEAR` / `MONTH` 달력 화면과 우측 `ARCHIVE STATS`(KPI · 스톡 · 장비 · 장소 · `MONTHLY RHYTHM` 롤 수) 집계가 100% 일치하도록 개선.
- **고해상도 Export 메모리 절감 및 코드베이스 정리:** 고해상도 Export 파이프라인의 메모리 사용량을 절감하고, 미사용 플러그인·중복 유틸·죽은 CSS 셀렉터를 정리하는 한편 오프라인 매뉴얼(`public/manual.html`)을 v0.2.1 실제 동작에 맞춰 현행화.
- **Windows 경로 호환성 강화:** `.wcat` 카탈로그 이름의 파일시스템 예약 문자 검증을 macOS·Windows 공통 규칙으로 통합하고 크로스플랫폼 경로 처리 호환성을 개선.

### Fixed

- **macOS 한글 IME 조합 안정화:** 스튜디오 인스펙터, 플로팅 리본 분할선 메모, 카탈로그 생성 폼 입력창 전반에 `isImeComposing` 가드를 적용해 한글 마지막 음절 조합 중 `Enter` / `Escape` 조기 제출·취소 및 잔여 음절 버그 수정, 한글 커스텀 필름 프리셋 ID 충돌 방지 보강.
- **시트 열기 미저장 변경사항 보호:** 외부 `.wsheet` 열기(`OPEN`) 및 카탈로그 시트 열기 시에도 미저장 변경사항 보호 모달이 동작하도록 보강.
- **실시간 동기화 · 루뻬 히트박스 · 레이아웃/번 블리드 Export 정합성 보강:** 프로젝트 상태 실시간 동기화, 루뻬 히트박스 판정, 플로팅 리본 및 우클릭 서브메뉴 뷰포트 클램핑, `120 6×12`(`1×6`) 레이아웃 및 Leader / Tail Burn 블리드의 프리뷰–Export 정합성 수정.

## [0.2.0] - 2026-12-27

### Added

- **Tail-Aligned Strip Cutting (`END` 모드 · 첫 줄 우측 정렬):** 뒤쪽부터 6컷/5컷 단위로 커팅하는 실제 암실/현상소 슬리빙 방식을 지원하며, 남은 첫 줄 스트립을 우측 끝선에 자동 정렬 (프리뷰 & PNG/JPEG/PDF 익스포트 1:1 일치).
- **Optical Leader / Tail Burn Rebate Bleed (`AUTO` / `OFF` / `MANUAL`):** 롤의 첫 컷 좌측 또는 마지막 컷 우측의 빛샘(탄 구간)을 자동 감지해 위·아래 리베이트와 외곽 테두리까지 암실 밀착인화 톤과 웜 할레이션으로 자연스럽게 연결.
- **macOS `.wcat` 자동 확장자 숨김:** macOS에서 `.wcat` 카탈로그 생성 및 열기 시 Foundation `NSURLExtensionHiddenKey`를 적용해 Finder에서 확장자를 깔끔하게 숨김.

### Improved

- **Warmscan 라이브 연동 안정화:** `session_id` 기반 재연결 시 기존 컷 증발 방지, Axum Body 제한 128MB 상향, 대용량 TIFF 파일 쓰기 경합 재시도 및 중복 컷 자동 무시 처리.

### Fixed

- **Windows CI & 크로스플랫폼 테스트 수정:** `file://` URL 경로 파싱 테스트의 Windows 호환성 수정 및 GitHub Actions Node.js 24 지원 버전(`@v6`) 업그레이드, 수동 실행(`workflow_dispatch`) 전용 전환.

## [0.1.0] - 2026-12-24

Initial release of **WarmSheet — Standalone Analog Contact Sheet Studio**.

### Added

- **ISO Film Rendering Engine & 43 Built-in Presets:** ISO 1007 135 (`36×24mm` 및 XPan `65×24mm`) · ISO 732 120 (`6×4.5`, `6×6`, `6×7`, `6×9`, `6×12`, `6×17`) 실물 물리 규격 밀착 시트 렌더링 엔진과 43종 내장 필름 프리셋(커스텀 JSON 프리셋, `AUTO` 컷 수 계산 및 끊긴 마지막 스트립 포함) 추가.
- **WebGL Optical Loupe (2×~8×):** 사용자 지정 단축키 호출, `OPTICAL` / `FLAT` 모드 전환, 배율별 광학 왜곡·색수차 감쇠 셰이더, 멀티프레임 심리스 컷 경계 프리뷰, 루뻬 위 `P` / `O` / `X` 즉시 마킹 지원.
- **Grease Pencil Markers & Strip Dividers:** 손그림 그리스 펜슬 마커(`PICK ○`, `REJECT ✕`), 오른손 기울기 마커 노트(`NOTE T`), 스마트 디프 자동 분할선(`↱`) · 수동 `SPLIT |` 마커 · 단발 예외 틱(`↓`) 추가.
- **Smart Roll Metadata & Cut Overrides:** 다중 촬영일·카메라·렌즈 칩, 날짜별 장소 및 촬영 내용 기록(지오태그 확장 스키마 포함), 롤 기본값(`DEF`) 상속 기반 `ONLY THIS` / `FROM HERE →` 컷 오버라이드 및 `SELECT` 플로팅 리본 추가.
- **`.wcat` Package SQLite Catalog & Archive Calendar:** macOS `.wcat` 단일 패키지 기반 SQLite 카탈로그(Finder 패키지 아이콘 및 더블클릭 열기 지원, Windows/Linux 디렉토리 구조 완벽 호환), 다중 카탈로그 스위처(최근 8개), `YEAR` / `MONTH` / `GRID` 아카이브 캘린더 구현.
- **`ARCHIVE STATS` Inspector:** 오른쪽 실시간 통계 인스펙터 추가(핵심 KPI, Keep Rate, 12개월 촬영 리듬 스파크바, Top 필름·장비·현상소·장소 클릭 필터링).
- **Darkroom Splash, Launcher & About Modal:** 다크룸 브랜드 스플래시 화면, 첫 실행 및 카탈로그 유실 복구 런처, 네이티브 메뉴바 `About WarmSheet` 모달 추가.
- **Cut Context Menu & External Editors:** 스트립 컷 우클릭 컨텍스트 메뉴 추가(Finder/파일 탐색기 원본 보기, Photoshop · Lightroom · Capture One 등 설치된 이미지 편집 앱 자동 감지 및 외부 실행, 원본 파일 재연결).
- **Multi-threaded Archival Export:** 멀티스레드 고해상도 PNG(고속 무손실) / JPEG / Archival PDF 내보내기(`Web 2400` / `Print 300 DPI` / `Archival 600 DPI`) 및 실시간 프로그레스 표시 구현.
- **Warmscan Live Receiver & Integrations:** Warmscan 라이브 수신용 로컬 HTTP 서버(`127.0.0.1:47891`), `warmsheet://import` Deep Link 및 CLI `--import` 인자 지원.
- **Offline/Web User Manual:** 오프라인/웹 겸용 단일 HTML 사용자 매뉴얼(`public/manual.html`) 및 앱 내 `Help → WarmSheet Manual` (`F1` / `?`) 뷰어 모달 추가.
- **Windows CI Artifact Workflow:** GitHub Actions Windows 아티팩트 자동 빌드 워크플로우(`.github/workflows/windows-artifact.yml`) 추가(`cargo test` 실행 및 NSIS 인스톨러 / `WarmSheet-standalone.exe` 업로드).

### Improved

- **Warm Lab Charcoal Design System:** Warm Lab Charcoal 플랫 매트 UI 팔레트와 1px 헤어라인 디자인 시스템으로 전체 인터페이스 시각 일관성 통일.
- **Darkroom Paper & 5000K Lightbox Surfaces:** Darkroom Fiber Matte Paper 및 사용감 있는 5000K Analog Lightbox 텍스처를 업그레이드하여 화면 프리뷰와 Rust 고해상도 내보내기 간 1:1 시각 일치 달성 및 E-6 슬라이드 텍스처 지원 추가.
- **Unsaved Changes Guard & Portable `.wsheet` Paths:** Tauri v2 미저장 변경사항 보호 모달(`NEW` · 카탈로그 전환 · 창 닫기/`⌘Q` 가로채기)을 강화하고 `.wsheet` 파일 이동 시 상대 경로 캐시가 자동으로 재해석되도록 개선.

### Fixed

- **Large 16-bit TIFF Import Memory Limit:** 400MB 이상 대용량 16-bit TIFF 이미지 임포트 시 발생하던 메모리 제한 초과 오류를 수정(`Limits::no_limits()` 적용, macOS `sips` 디코딩 폴백 추가, 대용량 파일 순차 처리 및 손상 파일 건별 에러 리포팅).
