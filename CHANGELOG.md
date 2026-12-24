# Changelog

All notable changes to **WarmSheet** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
