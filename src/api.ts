import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  CatalogFacets,
  CatalogFilter,
  CatalogInfo,
  CatalogSheetEntry,
  ExportProgressEvent,
  ExportRequest,
  ExportResult,
  ExternalEditorApp,
  FilmStockPreset,
  FolderRelinkResponse,
  FrameItem,
  ReceiverStatus,
  RescanReport,
  RollBurnDetection,
  StartupCatalogStatus,
  WsheetProject,
} from "./types";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function toAssetUrl(path: string | null | undefined): string | null {
  if (!path) return null;
  if (path.startsWith("data:") || path.startsWith("blob:") || path.startsWith("http")) {
    return path;
  }
  if (isTauriRuntime()) {
    return convertFileSrc(path);
  }
  return path;
}

export async function getFilmPresets(): Promise<FilmStockPreset[]> {
  return invoke<FilmStockPreset[]>("get_film_presets");
}

export async function saveCustomFilmPreset(preset: FilmStockPreset): Promise<FilmStockPreset[]> {
  return invoke<FilmStockPreset[]>("save_custom_film_preset", { preset });
}

export async function deleteCustomFilmPreset(presetId: string): Promise<FilmStockPreset[]> {
  return invoke<FilmStockPreset[]>("delete_custom_film_preset", { presetId });
}

export async function getProject(): Promise<WsheetProject> {
  return invoke<WsheetProject>("get_project");
}

export async function updateProject(project: WsheetProject): Promise<WsheetProject> {
  return invoke<WsheetProject>("update_project", { project });
}

export async function newProject(): Promise<WsheetProject> {
  return invoke<WsheetProject>("new_project");
}

export async function importImages(paths: string[]): Promise<WsheetProject> {
  return invoke<WsheetProject>("import_images", { paths });
}

export async function saveWsheetProject(path: string, project: WsheetProject): Promise<WsheetProject> {
  return invoke<WsheetProject>("save_wsheet_project", { path, project });
}

export async function openWsheetProject(path: string): Promise<WsheetProject> {
  return invoke<WsheetProject>("open_wsheet_project", { path });
}

export async function relinkSingleFrame(frameId: string, newPath: string): Promise<WsheetProject> {
  return invoke<WsheetProject>("relink_frame_command", { frameId, newPath });
}

export async function relinkFolderBatch(folderPath: string): Promise<FolderRelinkResponse> {
  return invoke<FolderRelinkResponse>("relink_folder_command", { folderPath });
}

export async function exportContactSheet(
  project: WsheetProject,
  request: ExportRequest,
): Promise<ExportResult> {
  return invoke<ExportResult>("export_sheet_command", { project, request });
}

export async function detectRollBurnBleed(
  project: WsheetProject,
): Promise<RollBurnDetection> {
  if (!isTauriRuntime()) {
    return { leader_ratio: 0, tail_ratio: 0 };
  }
  return invoke<RollBurnDetection>("detect_roll_burn_bleed", { project });
}

export async function getReceiverStatus(): Promise<ReceiverStatus> {
  return invoke<ReceiverStatus>("get_receiver_status");
}

// =========================================================================
// SQLITE CATALOG & MANAGED LIBRARY API
// =========================================================================

export async function getStartupCatalogStatus(): Promise<StartupCatalogStatus> {
  return invoke<StartupCatalogStatus>("get_startup_catalog_status");
}

export async function getCatalogInfo(): Promise<CatalogInfo> {
  return invoke<CatalogInfo>("get_catalog_info");
}

export async function setCatalogLibraryDir(newDir: string): Promise<CatalogInfo> {
  return invoke<CatalogInfo>("set_catalog_library_dir", { newDir });
}

export async function createCatalogPackage(
  parentDir: string,
  name: string,
): Promise<CatalogInfo> {
  return invoke<CatalogInfo>("create_catalog_package", { parentDir, name });
}

export async function openCatalogPackage(path: string): Promise<CatalogInfo> {
  return invoke<CatalogInfo>("open_catalog_package", { path });
}

export async function removeRecentCatalog(path: string): Promise<CatalogInfo> {
  return invoke<CatalogInfo>("remove_recent_catalog", { path });
}

export async function revealCatalogInFinder(): Promise<void> {
  return invoke<void>("reveal_catalog_in_finder");
}

export async function revealFileInFinder(path: string): Promise<void> {
  return invoke<void>("reveal_file_in_finder", { path });
}

export async function listInstalledImageEditors(): Promise<ExternalEditorApp[]> {
  return invoke<ExternalEditorApp[]>("list_installed_image_editors");
}

export async function openFileWithApp(
  filePath: string,
  appPath?: string | null,
  rememberCustom?: boolean,
): Promise<void> {
  return invoke<void>("open_file_with_app", {
    filePath,
    appPath: appPath ?? null,
    rememberCustom: rememberCustom ?? false,
  });
}

export async function saveSheetToCatalog(project: WsheetProject): Promise<WsheetProject> {
  return invoke<WsheetProject>("save_sheet_to_catalog", { project });
}

export async function queryCatalogSheets(
  filter: CatalogFilter = {},
): Promise<CatalogSheetEntry[]> {
  return invoke<CatalogSheetEntry[]>("query_catalog_sheets", { filter });
}

export async function getCatalogFacets(): Promise<CatalogFacets> {
  return invoke<CatalogFacets>("get_catalog_facets");
}

export async function importWsheetToCatalog(path: string): Promise<CatalogSheetEntry> {
  return invoke<CatalogSheetEntry>("import_wsheet_to_catalog", { path });
}

export async function rescanCatalogLibrary(): Promise<RescanReport> {
  return invoke<RescanReport>("rescan_catalog_library");
}

export async function deleteCatalogSheet(
  sheetId: string,
  deleteFiles: boolean,
): Promise<boolean> {
  return invoke<boolean>("delete_catalog_sheet", { sheetId, deleteFiles });
}

export async function pickImageFilesDialog(): Promise<string[]> {
  const result = await open({
    multiple: true,
    title: "Import Film Scans (JPEG, PNG, TIFF)",
    filters: [
      {
        name: "Film Scans",
        extensions: ["jpg", "jpeg", "png", "tif", "tiff", "webp", "bmp"],
      },
    ],
  });
  if (!result) return [];
  return Array.isArray(result) ? result : [result];
}

export async function pickSingleImageDialog(): Promise<string | null> {
  const result = await open({
    multiple: false,
    title: "원본 파일 다시 연결 (Relink Original)",
    filters: [
      {
        name: "Film Scans",
        extensions: ["jpg", "jpeg", "png", "tif", "tiff", "webp", "bmp"],
      },
    ],
  });
  if (!result) return null;
  return Array.isArray(result) ? result[0] ?? null : result;
}

export async function pickFolderDialog(
  title = "원본 폴더 일괄 연결 (Batch Relink Folder)",
): Promise<string | null> {
  const result = await open({
    directory: true,
    multiple: false,
    title,
  });
  if (!result) return null;
  return Array.isArray(result) ? result[0] ?? null : result;
}

export async function pickApplicationDialog(): Promise<string | null> {
  const result = await open({
    directory: false,
    multiple: false,
    defaultPath: "/Applications",
    title: "연결 프로그램 선택 (Application)",
    filters: [{ name: "Application", extensions: ["app", "exe"] }],
  });
  if (!result) return null;
  return Array.isArray(result) ? result[0] ?? null : result;
}

export async function openCatalogPackageDialog(): Promise<string | null> {
  const result = await open({
    directory: false,
    multiple: false,
    title: "카탈로그 열기 (.wcat)",
    filters: [{ name: "WarmSheet Catalog", extensions: ["wcat"] }],
  });
  if (!result) return null;
  return Array.isArray(result) ? result[0] ?? null : result;
}

export async function openLegacyCatalogFolderDialog(): Promise<string | null> {
  const result = await open({
    directory: true,
    multiple: false,
    title: "폴더로 카탈로그 열기 (WarmSheet Library)",
  });
  if (!result) return null;
  return Array.isArray(result) ? result[0] ?? null : result;
}

export async function openWsheetDialog(): Promise<string | null> {
  const result = await open({
    multiple: false,
    title: "Open WarmSheet Project (.wsheet)",
    filters: [{ name: "WarmSheet Project", extensions: ["wsheet"] }],
  });
  if (!result) return null;
  return Array.isArray(result) ? result[0] ?? null : result;
}

export async function saveWsheetDialog(defaultName: string): Promise<string | null> {
  return save({
    title: "Save WarmSheet Project (.wsheet)",
    defaultPath: defaultName.endsWith(".wsheet") ? defaultName : `${defaultName}.wsheet`,
    filters: [{ name: "WarmSheet Project", extensions: ["wsheet"] }],
  });
}

export async function saveExportDialog(
  defaultName: string,
  ext: "png" | "jpg" | "pdf",
): Promise<string | null> {
  const label = ext === "png" ? "PNG Image" : ext === "jpg" ? "JPEG Image" : "PDF Document";
  return save({
    title: `Export Contact Sheet (${ext.toUpperCase()})`,
    defaultPath: `${defaultName}.${ext}`,
    filters: [{ name: label, extensions: [ext] }],
  });
}

export async function subscribeWarmscanEvents(handlers: {
  onProjectUpdated: (proj: WsheetProject) => void;
  onFrameIngested?: (frame: FrameItem) => void;
  onSessionStarted?: (proj: WsheetProject) => void;
}): Promise<UnlistenFn[]> {
  if (!isTauriRuntime()) return [];
  const unlisteners: UnlistenFn[] = [];
  unlisteners.push(
    await listen<WsheetProject>("warmsheet://project-updated", (e) => {
      handlers.onProjectUpdated(e.payload);
    }),
  );
  if (handlers.onFrameIngested) {
    unlisteners.push(
      await listen<FrameItem>("warmsheet://frame-ingested", (e) => {
        handlers.onFrameIngested?.(e.payload);
      }),
    );
  }
  if (handlers.onSessionStarted) {
    unlisteners.push(
      await listen<WsheetProject>("warmsheet://session-started", (e) => {
        handlers.onSessionStarted?.(e.payload);
      }),
    );
  }
  return unlisteners;
}

export interface ImportProgressEvent {
  completed: number;
  total: number;
  filename: string;
  frame: FrameItem | null;
  error?: string | null;
}

export async function subscribeImportProgress(
  onProgress: (ev: ImportProgressEvent) => void,
): Promise<UnlistenFn | null> {
  if (!isTauriRuntime()) return null;
  return listen<ImportProgressEvent>("warmsheet://import-progress", (e) => {
    onProgress(e.payload);
  });
}

export async function subscribeExportProgress(
  onProgress: (ev: ExportProgressEvent) => void,
): Promise<UnlistenFn | null> {
  if (!isTauriRuntime()) return null;
  return listen<ExportProgressEvent>("warmsheet://export-progress", (e) => {
    onProgress(e.payload);
  });
}

export async function subscribeCatalogSwitched(
  onSwitched: (info: CatalogInfo) => void,
): Promise<UnlistenFn | null> {
  if (!isTauriRuntime()) return null;
  return listen<CatalogInfo>("warmsheet://catalog-switched", (e) => {
    onSwitched(e.payload);
  });
}

export async function subscribeOpenAbout(
  onOpen: () => void,
): Promise<UnlistenFn | null> {
  if (!isTauriRuntime()) return null;
  return listen("warmsheet://open-about", () => {
    onOpen();
  });
}

export async function subscribeOpenManual(
  onOpen: () => void,
): Promise<UnlistenFn | null> {
  if (!isTauriRuntime()) return null;
  return listen("warmsheet://open-manual", () => {
    onOpen();
  });
}

export async function subscribeFileDrop(
  onHover: (hovering: boolean) => void,
  onDropPaths: (paths: string[]) => void,
): Promise<UnlistenFn | null> {
  if (!isTauriRuntime()) return null;
  const webview = getCurrentWebview();
  return webview.onDragDropEvent((event) => {
    if (event.payload.type === "enter" || event.payload.type === "over") {
      onHover(true);
    } else if (event.payload.type === "leave") {
      onHover(false);
    } else if (event.payload.type === "drop") {
      onHover(false);
      if (event.payload.paths.length > 0) {
        onDropPaths(event.payload.paths);
      }
    }
  });
}
