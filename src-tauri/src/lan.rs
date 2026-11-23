use crate::{
    execute_get_client_config_local, execute_get_deployment_local,
    execute_get_layout_offsets_local, execute_increment_series_local,
    execute_reset_qb_permission_local, execute_save_history_dr_local,
    execute_save_layout_offsets_local, execute_search_document_local,
    execute_sync_series_floor_local, execute_update_ac_no_local, execute_update_series_local,
    execute_update_signatory_local, AppDeploymentConfig, AppState, HistoryDRDetails,
    SignatoryData,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

const DISCOVERY_MAGIC_REQ: &str = "QBSI_DISCOVER_HOST_V1";

#[derive(Debug, Serialize, Deserialize)]
struct LanRpcRequest {
    pub method: String,
    pub params: Value,
}

#[derive(Debug, Serialize, Deserialize)]
struct LanRpcResponse {
    pub ok: bool,
    pub data: Value,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredHostInfo {
    pub host_ip: String,
    pub port: u16,
    pub default_client: String,
    pub enabled_clients: Vec<String>,
}

/// Detects the primary local LAN IPv4 address of this machine without sending any traffic.
pub fn detect_local_lan_ip() -> String {
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(local_addr) = socket.local_addr() {
                return local_addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

/// Sends a JSON-RPC request over TCP to the QBSI Host Server on the LAN.
pub fn call_remote_host(
    server_host: &str,
    server_port: u16,
    method: &str,
    params: Value,
    timeout_secs: u64,
) -> Result<Value, String> {
    let host_trimmed = server_host.trim();
    if host_trimmed.is_empty() {
        return Err("Host Server IP address is not configured.".to_string());
    }

    let target = format!("{}:{}", host_trimmed, server_port);
    let addr: SocketAddr = target
        .to_socket_addrs()
        .map_err(|e| format!("Invalid Host Server address '{}': {}", target, e))?
        .next()
        .ok_or_else(|| format!("Could not resolve Host Server address '{}'.", target))?;

    let mut stream =
        TcpStream::connect_timeout(&addr, Duration::from_millis(1200)).map_err(|e| {
            format!(
                "Cannot connect to QBSI Host Server at {} ({}). Ensure the Host PC is running QBSI in Host/Server Mode or click 'Auto-Find Host'.",
                target, e
            )
        })?;

    let _ = stream.set_read_timeout(Some(Duration::from_secs(timeout_secs)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let req = LanRpcRequest {
        method: method.to_string(),
        params,
    };
    let mut payload = serde_json::to_string(&req).map_err(|e| e.to_string())?;
    payload.push('\n');

    stream
        .write_all(payload.as_bytes())
        .map_err(|e| format!("Failed to send request to Host Server {}: {}", target, e))?;
    let _ = stream.flush();

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("Failed reading response from Host Server {}: {}", target, e))?;

    if line.trim().is_empty() {
        return Err(format!("Empty response from Host Server at {}.", target));
    }

    let resp: LanRpcResponse = serde_json::from_str(line.trim())
        .map_err(|e| format!("Invalid response from Host Server {}: {}", target, e))?;

    if resp.ok {
        Ok(resp.data)
    } else {
        Err(resp.error)
    }
}

/// Fast UDP-only broadcast check (~300ms) used for automatic silent failover without scanning 254 IPs.
pub fn discover_host_via_udp_fast(preferred_port: u16) -> Option<DiscoveredHostInfo> {
    let tcp_port = if preferred_port == 0 { 8787 } else { preferred_port };
    let udp_port = tcp_port.saturating_add(1);
    let local_ip = detect_local_lan_ip();

    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    let _ = sock.set_broadcast(true);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(300)));

    let mut broadcast_targets = vec![format!("255.255.255.255:{}", udp_port)];
    let parts: Vec<&str> = local_ip.split('.').collect();
    if parts.len() == 4 {
        broadcast_targets.push(format!(
            "{}.{}.{}.255:{}",
            parts[0], parts[1], parts[2], udp_port
        ));
    }

    for bcast in &broadcast_targets {
        let _ = sock.send_to(DISCOVERY_MAGIC_REQ.as_bytes(), bcast);
    }

    let mut buf = [0u8; 1024];
    if let Ok((len, peer_addr)) = sock.recv_from(&mut buf) {
        if let Ok(text) = std::str::from_utf8(&buf[..len]) {
            if let Ok(mut info) = serde_json::from_str::<DiscoveredHostInfo>(text.trim()) {
                if info.host_ip.is_empty() || info.host_ip == "127.0.0.1" {
                    info.host_ip = peer_addr.ip().to_string();
                }
                return Some(info);
            }
        }
    }
    None
}

/// Full LAN Discovery (invoked when the user clicks "Auto-Find Host"):
/// 1. Tries fast UDP broadcast discovery (~300ms).
/// 2. Falls back to a parallel TCP `/24` subnet scan on `port`.
pub fn discover_host_on_lan(preferred_port: u16) -> Result<DiscoveredHostInfo, String> {
    let tcp_port = if preferred_port == 0 { 8787 } else { preferred_port };
    if let Some(info) = discover_host_via_udp_fast(tcp_port) {
        return Ok(info);
    }

    let local_ip = detect_local_lan_ip();
    let parts: Vec<&str> = local_ip.split('.').collect();
    if parts.len() == 4 {
        let prefix = format!("{}.{}.{}", parts[0], parts[1], parts[2]);
        let (tx, rx) = mpsc::channel::<DiscoveredHostInfo>();

        for chunk_start in (1..=254u16).step_by(64) {
            let chunk_end = (chunk_start + 63).min(254);
            let mut handles = Vec::new();

            for last_octet in chunk_start..=chunk_end {
                let candidate_ip = format!("{}.{}", prefix, last_octet);
                let tx_clone = tx.clone();
                handles.push(thread::spawn(move || {
                    let target = format!("{}:{}", candidate_ip, tcp_port);
                    if let Ok(mut addrs) = target.to_socket_addrs() {
                        if let Some(addr) = addrs.next() {
                            if TcpStream::connect_timeout(&addr, Duration::from_millis(180)).is_ok()
                            {
                                if let Ok(val) = call_remote_host(
                                    &candidate_ip,
                                    tcp_port,
                                    "ping",
                                    json!({}),
                                    2,
                                ) {
                                    let default_client = val
                                        .get("defaultClient")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("Enclosure")
                                        .to_string();
                                    let enabled_clients: Vec<String> = val
                                        .get("enabledClients")
                                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                                        .unwrap_or_else(|| vec![default_client.clone()]);

                                    let _ = tx_clone.send(DiscoveredHostInfo {
                                        host_ip: candidate_ip,
                                        port: tcp_port,
                                        default_client,
                                        enabled_clients,
                                    });
                                }
                            }
                        }
                    }
                }));
            }

            for h in handles {
                let _ = h.join();
            }
            if let Ok(found) = rx.try_recv() {
                return Ok(found);
            }
        }
    }

    Err(format!(
        "No active QBSI Host Server found on local network ({}/24, Port {}). Please make sure the Server PC has QBSI open and is set to 'Host / Server PC' mode.",
        local_ip, tcp_port
    ))
}

/// Ensures the background LAN TCP Listener AND UDP Auto-Discovery Responder are running when `network_mode == "host"`.
pub fn ensure_lan_server_running(state: Arc<AppState>, port: u16) {
    let mut active_port_guard = match state.active_server_port.lock() {
        Ok(g) => g,
        Err(_) => return,
    };

    if *active_port_guard == port && port != 0 {
        return;
    }

    let bind_addr = format!("0.0.0.0:{}", port);
    match TcpListener::bind(&bind_addr) {
        Ok(listener) => {
            *active_port_guard = port;
            drop(active_port_guard);

            // Spawn TCP JSON-RPC Listener
            let state_tcp = Arc::clone(&state);
            thread::spawn(move || {
                for incoming in listener.incoming() {
                    if let Ok(stream) = incoming {
                        if let Ok(curr_port) = state_tcp.active_server_port.lock() {
                            if *curr_port != port {
                                break;
                            }
                        }
                        let peer_state = Arc::clone(&state_tcp);
                        thread::spawn(move || {
                            handle_lan_client_stream(peer_state, stream);
                        });
                    }
                }
            });

            // Spawn UDP Auto-Discovery Responder on `port + 1` (e.g. 8788)
            let udp_port = port.saturating_add(1);
            let udp_bind = format!("0.0.0.0:{}", udp_port);
            if let Ok(udp_sock) = UdpSocket::bind(&udp_bind) {
                // Set a 2-second read timeout so the loop periodically checks active_server_port
                let _ = udp_sock.set_read_timeout(Some(Duration::from_secs(2)));
                let state_udp = Arc::clone(&state);
                thread::spawn(move || {
                    let mut buf = [0u8; 512];
                    loop {
                        if let Ok(curr_port) = state_udp.active_server_port.lock() {
                            if *curr_port != port {
                                break;
                            }
                        }
                        if let Ok((len, src_addr)) = udp_sock.recv_from(&mut buf) {
                            if let Ok(msg) = std::str::from_utf8(&buf[..len]) {
                                if msg.trim() == DISCOVERY_MAGIC_REQ {
                                    let dep = execute_get_deployment_local(&state_udp).unwrap_or(
                                        AppDeploymentConfig {
                                            enabled_clients: vec!["Enclosure".to_string()],
                                            default_client: "Enclosure".to_string(),
                                            network_mode: "host".to_string(),
                                            server_host: detect_local_lan_ip(),
                                            server_port: port,
                                            local_ip: detect_local_lan_ip(),
                                        },
                                    );
                                    let info = DiscoveredHostInfo {
                                        host_ip: detect_local_lan_ip(),
                                        port,
                                        default_client: dep.default_client,
                                        enabled_clients: dep.enabled_clients,
                                    };
                                    if let Ok(reply) = serde_json::to_string(&info) {
                                        let _ = udp_sock.send_to(reply.as_bytes(), src_addr);
                                    }
                                }
                            }
                        }
                    }
                });
            }
        }
        Err(err) => {
            crate::log_to_file(
                &state.appdata_dir,
                "app_log.txt",
                &format!("Failed to bind QBSI Host Server on {}: {}", bind_addr, err),
            );
        }
    }
}

fn handle_lan_client_stream(state: Arc<AppState>, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    let cloned_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };

    let mut reader = BufReader::new(cloned_stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
        return;
    }

    let response = match serde_json::from_str::<LanRpcRequest>(line.trim()) {
        Ok(req) => dispatch_rpc_request(&state, req),
        Err(e) => LanRpcResponse {
            ok: false,
            data: Value::Null,
            error: format!("Malformed JSON-RPC request: {}", e),
        },
    };

    if let Ok(mut out) = serde_json::to_string(&response) {
        out.push('\n');
        let _ = stream.write_all(out.as_bytes());
        let _ = stream.flush();
    }
}

fn dispatch_rpc_request(state: &AppState, req: LanRpcRequest) -> LanRpcResponse {
    let res: Result<Value, String> = match req.method.as_str() {
        "ping" => {
            let dep = execute_get_deployment_local(state).unwrap_or(AppDeploymentConfig {
                enabled_clients: vec!["Enclosure".to_string()],
                default_client: "Enclosure".to_string(),
                network_mode: "host".to_string(),
                server_host: detect_local_lan_ip(),
                server_port: 8787,
                local_ip: detect_local_lan_ip(),
            });
            Ok(json!({
                "status": "online",
                "hostIp": detect_local_lan_ip(),
                "enabledClients": dep.enabled_clients,
                "defaultClient": dep.default_client,
            }))
        }
        "get_deployment" => execute_get_deployment_local(state)
            .and_then(|d| serde_json::to_value(d).map_err(|e| e.to_string())),
        "get_client_config" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            execute_get_client_config_local(state, client)
                .and_then(|c| serde_json::to_value(c).map_err(|e| e.to_string()))
        }
        "update_series_number" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            let series_number = req
                .params
                .get("seriesNumber")
                .and_then(|v| v.as_i64())
                .unwrap_or(1) as i32;
            execute_update_series_local(state, client, series_number).map(|_| json!(true))
        }
        "increment_series_number" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            execute_increment_series_local(state, client).map(|next| json!(next))
        }
        "sync_series_floor" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            let min_series = req
                .params
                .get("minSeries")
                .and_then(|v| v.as_i64())
                .unwrap_or(1) as i32;
            execute_sync_series_floor_local(state, client, min_series).map(|max_val| json!(max_val))
        }
        "update_ac_no_and_date" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            let ac_no = req
                .params
                .get("acNo")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let date_issued = req
                .params
                .get("dateIssued")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            execute_update_ac_no_local(state, client, ac_no, date_issued).map(|_| json!(true))
        }
        "update_signatory" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            let sig_val = req.params.get("signatory").cloned().unwrap_or(Value::Null);
            serde_json::from_value::<SignatoryData>(sig_val)
                .map_err(|e| e.to_string())
                .and_then(|sig| execute_update_signatory_local(state, client, sig))
                .map(|_| json!(true))
        }
        "save_history_dr" => {
            let det_val = req.params.get("details").cloned().unwrap_or(Value::Null);
            serde_json::from_value::<HistoryDRDetails>(det_val)
                .map_err(|e| e.to_string())
                .and_then(|det| execute_save_history_dr_local(state, det))
                .map(|_| json!(true))
        }
        "search_document" => {
            let client = req
                .params
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("Enclosure")
                .to_string();
            let form_type = req
                .params
                .get("formType")
                .and_then(|v| v.as_str())
                .unwrap_or("Sales Invoice")
                .to_string();
            let ref_number = req
                .params
                .get("refNumber")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            execute_search_document_local(state, client, form_type, ref_number)
                .and_then(|res| serde_json::to_value(res).map_err(|e| e.to_string()))
        }
        "reset_qb_permission" => execute_reset_qb_permission_local(state).map(|msg| json!(msg)),
        "get_layout_offsets" => {
            let layout_key = req
                .params
                .get("layoutKey")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            execute_get_layout_offsets_local(state, layout_key).map(|s| json!(s))
        }
        "save_layout_offsets" => {
            let layout_key = req
                .params
                .get("layoutKey")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let offsets_json = req
                .params
                .get("offsetsJson")
                .and_then(|v| v.as_str())
                .unwrap_or("{}")
                .to_string();
            execute_save_layout_offsets_local(state, layout_key, offsets_json).map(|_| json!(true))
        }
        other => Err(format!("Unsupported RPC method '{}'", other)),
    };

    match res {
        Ok(data) => LanRpcResponse {
            ok: true,
            data,
            error: String::new(),
        },
        Err(error) => LanRpcResponse {
            ok: false,
            data: Value::Null,
            error,
        },
    }
}
