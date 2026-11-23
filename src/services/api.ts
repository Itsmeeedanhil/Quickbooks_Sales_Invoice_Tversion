import { invoke } from "@tauri-apps/api/core";
import {
  AppDeploymentConfig,
  ClientConfigResponse,
  ClientId,
  DiscoveredHostInfo,
  DocumentSearchResult,
  FormType,
  HistoryDRDetails,
  LayoutOffsetsMap,
  NetworkMode,
  SignatoryData,
} from "../types";

export async function getClientConfig(client: ClientId): Promise<ClientConfigResponse> {
  return await invoke<ClientConfigResponse>("get_client_config", { client });
}

export async function updateSeriesNumber(client: ClientId, seriesNumber: number): Promise<void> {
  await invoke("update_series_number", { client, seriesNumber });
}

export async function incrementSeriesNumber(client: ClientId): Promise<number> {
  return await invoke<number>("increment_series_number", { client });
}

export async function updateAcNoAndDate(
  client: ClientId,
  acNo: string,
  dateIssued: string
): Promise<void> {
  await invoke("update_ac_no_and_date", { client, acNo, dateIssued });
}

export async function updateSignatory(client: ClientId, signatory: SignatoryData): Promise<void> {
  await invoke("update_signatory", { client, signatory });
}

export async function saveHistoryDr(details: HistoryDRDetails): Promise<void> {
  await invoke("save_history_dr", { details });
}

export async function searchDocument(
  client: ClientId,
  formType: FormType,
  refNumber: string
): Promise<DocumentSearchResult> {
  return await invoke<DocumentSearchResult>("search_document", {
    client,
    formType,
    refNumber,
  });
}

export async function resetQbPermission(): Promise<string> {
  return await invoke<string>("reset_qb_permission");
}

export async function getAppDeploymentConfig(): Promise<AppDeploymentConfig> {
  return await invoke<AppDeploymentConfig>("get_app_deployment_config");
}

export async function verifyProgrammerPasscode(passcode: string): Promise<boolean> {
  return await invoke<boolean>("verify_programmer_passcode", { passcode });
}

export async function saveAppDeploymentConfig(
  passcode: string,
  enabledClients: ClientId[],
  defaultClient: ClientId,
  networkMode: NetworkMode,
  serverHost: string,
  serverPort: number,
  newPasscode?: string
): Promise<AppDeploymentConfig> {
  return await invoke<AppDeploymentConfig>("save_app_deployment_config", {
    passcode,
    enabledClients,
    defaultClient,
    networkMode,
    serverHost,
    serverPort,
    newPasscode: newPasscode || null,
  });
}

export async function testLanConnection(
  serverHost: string,
  serverPort: number
): Promise<string> {
  return await invoke<string>("test_lan_connection", {
    serverHost,
    serverPort,
  });
}

export async function autoFindLanHost(
  preferredPort: number,
  saveForClient: boolean
): Promise<DiscoveredHostInfo> {
  return await invoke<DiscoveredHostInfo>("auto_find_lan_host", {
    preferredPort,
    saveForClient,
  });
}

export async function getLayoutOffsets(layoutKey: string): Promise<LayoutOffsetsMap> {
  try {
    const raw = await invoke<string>("get_layout_offsets", { layoutKey });
    return raw ? JSON.parse(raw) : {};
  } catch {
    return {};
  }
}

export async function saveLayoutOffsets(
  layoutKey: string,
  offsets: LayoutOffsetsMap
): Promise<void> {
  await invoke("save_layout_offsets", {
    layoutKey,
    offsetsJson: JSON.stringify(offsets),
  });
}
