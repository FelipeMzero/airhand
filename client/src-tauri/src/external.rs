//! Integração e motor do **iRemote Externo** (baseado no núcleo Rust/FFI do RustDesk,
//! analisado via REA — `RustDesk.exe` + `librustdesk.dll`, sem necessidade de servidor próprio)
//! e diagnóstico rápido de rede (Relay + LAN + DNS).

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::config;
use crate::update;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Estado de instalação do cliente externo (iRemote Externo / RustDesk) neste Windows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalAppStatus {
    pub installed: bool,
    pub path: Option<String>,
    pub variant: Option<&'static str>,
    pub release_url: String,
}

/// Dispositivo remoto salvo no iRemote Externo (exposto à interface sem nunca expor a senha).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalPeerView {
    pub id: String,
    pub alias: Option<String>,
    pub last_used: u64,
    pub has_saved_password: bool,
}

/// Estado completo do motor externo RustDesk embarcado (ID de 9 dígitos, serviço Windows,
/// configuração pós-instalação da senha de acesso remoto, servidor P2P/custom e peers salvos).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalEngineState {
    pub available: bool,
    pub engine_path: Option<String>,
    pub device_id: Option<String>,
    pub service_installed: bool,
    pub service_running: bool,
    pub has_permanent_password: bool,
    pub verification_method: String,
    pub approve_mode: String,
    pub relay_server: String,
    pub relay_key: String,
    pub saved_peers: Vec<ExternalPeerView>,
    pub last_error: Option<String>,
}

/// Requisição de conexão externa usando o mesmo método de conexão do iRemote.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalConnectRequest {
    pub peer_id: String,
    /// `"password"` | `"consent"` | `"temporary"`
    #[serde(default = "default_auth_mode")]
    pub auth_mode: String,
    /// Senha digitada (acesso remoto ou código temporário de 6 dígitos)
    #[serde(default)]
    pub password: Option<String>,
    /// `"desktop"` | `"file-transfer"`
    #[serde(default = "default_conn_mode")]
    pub mode: String,
    /// Preset de qualidade do iRemote (`saver` | `balanced` | `smooth` | `hd` | `native`)
    #[serde(default)]
    pub quality: Option<String>,
    /// Salvar dispositivo na lista "Meus dispositivos"
    #[serde(default = "default_true")]
    pub save_device: bool,
    /// Salvar a senha deste dispositivo no cofre DPAPI
    #[serde(default)]
    pub save_password: bool,
    /// Usar senha padrão salva no DPAPI caso nenhuma senha tenha sido digitada
    #[serde(default = "default_true")]
    pub use_default_password: bool,
    #[serde(default)]
    pub alias: Option<String>,
}

fn default_auth_mode() -> String {
    "password".into()
}
fn default_conn_mode() -> String {
    "desktop".into()
}
fn default_true() -> bool {
    true
}

/// Gerenciamento de dispositivos externos salvos e senhas no cofre DPAPI.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalPeerManageRequest {
    /// `"rename"` | `"setPassword"` | `"clearPassword"` | `"remove"` | `"clearAll"`
    pub action: String,
    #[serde(default)]
    pub peer_id: Option<String>,
    #[serde(default)]
    pub alias: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
}

/// Resultado do diagnóstico rápido de rede (Relay + LAN + DNS).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkDiagnostics {
    pub server: String,
    pub relay_resolved: Option<String>,
    pub relay_reachable: bool,
    pub relay_rtt_ms: Option<u64>,
    pub lan_discovery_port: u16,
    pub lan_direct_port: Option<u16>,
    pub lan_peers_found: usize,
    pub local_ips: Vec<String>,
}

// ───────────────────────────── Estado persistido (JSON + DPAPI) ─────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredPeer {
    id: String,
    #[serde(default)]
    alias: Option<String>,
    #[serde(default)]
    last_used: u64,
    /// Senha criptografada via Windows DPAPI (`config::secret::Kind::ExternalPeerPassword`).
    #[serde(default)]
    sealed_password: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ExternalStore {
    #[serde(default)]
    has_permanent_password: bool,
    #[serde(default = "default_verification_method")]
    verification_method: String,
    #[serde(default = "default_approve_mode")]
    approve_mode: String,
    #[serde(default)]
    relay_server: String,
    #[serde(default)]
    relay_key: String,
    #[serde(default)]
    peers: Vec<StoredPeer>,
}

fn default_verification_method() -> String {
    "use-both-passwords".into()
}

fn default_approve_mode() -> String {
    "both".into()
}

impl Default for ExternalStore {
    fn default() -> Self {
        Self {
            has_permanent_password: false,
            verification_method: default_verification_method(),
            approve_mode: default_approve_mode(),
            relay_server: String::new(),
            relay_key: String::new(),
            peers: Vec::new(),
        }
    }
}

fn store_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            return Some(local.join("iRemote").join("external-state.json"));
        }
    }
    config::path().and_then(|p| p.parent().map(|d| d.join("external-state.json")))
}

fn legacy_store_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            return Some(local.join("iRemote Externo").join("external-state.json"));
        }
    }
    None
}

fn load_store() -> ExternalStore {
    if let Some(p) = store_path()
        && let Ok(s) = std::fs::read_to_string(&p)
        && let Ok(parsed) = serde_json::from_str::<ExternalStore>(&s)
    {
        return parsed;
    }
    if let Some(p) = legacy_store_path()
        && let Ok(s) = std::fs::read_to_string(&p)
        && let Ok(parsed) = serde_json::from_str::<ExternalStore>(&s)
    {
        return parsed;
    }
    ExternalStore::default()
}

fn save_store(store: &ExternalStore) -> Result<(), String> {
    let Some(p) = store_path() else {
        return Ok(());
    };
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Falha ao criar pasta de configuração externa: {e}"))?;
    }
    let json = serde_json::to_string_pretty(store)
        .map_err(|e| format!("Falha ao serializar estado externo: {e}"))?;
    let tmp = p.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, json.as_bytes())
        .map_err(|e| format!("Falha ao gravar estado externo: {e}"))?;
    std::fs::rename(&tmp, &p).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Falha ao salvar estado externo: {e}")
    })
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn sanitize_peer_id(raw: &str) -> String {
    let trimmed = raw.trim();
    // Se parece ID numérico do RustDesk com espaços (ex.: "123 456 789"), remove espaços.
    let no_spaces: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if !no_spaces.is_empty() && no_spaces.chars().all(|c| c.is_ascii_digit()) {
        return no_spaces;
    }
    trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_'))
        .collect()
}

fn validate_verification_method(v: &str) -> Result<&'static str, String> {
    match v.trim() {
        "use-both-passwords" => Ok("use-both-passwords"),
        "use-permanent-password" => Ok("use-permanent-password"),
        "use-temporary-password" => Ok("use-temporary-password"),
        other => Err(format!("Método de verificação inválido: {other}")),
    }
}

fn validate_approve_mode(v: &str) -> Result<&'static str, String> {
    match v.trim() {
        "both" => Ok("both"),
        "password" => Ok("password"),
        "click" => Ok("click"),
        other => Err(format!("Modo de aprovação inválido: {other}")),
    }
}

// ───────────────────────────── Descoberta do app e do motor RustDesk ─────────────────────────────

fn candidate_paths() -> Vec<(&'static str, PathBuf)> {
    let mut list = Vec::new();
    #[cfg(windows)]
    {
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            list.push(("iremote-externo", dir.join("iRemoteExterno.exe")));
            list.push(("iremote-externo", dir.join("iremote-externo.exe")));
            list.push(("rustdesk", dir.join("engine").join("RustDesk.exe")));
            list.push(("rustdesk", dir.join("rustdesk.exe")));
        }
        for env_key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Ok(base) = std::env::var(env_key) {
                let p = PathBuf::from(&base);
                list.push((
                    "iremote-externo",
                    p.join("iRemote Externo").join("iRemoteExterno.exe"),
                ));
                list.push((
                    "iremote-externo",
                    p.join("iRemote Externo").join("iremote-externo.exe"),
                ));
                list.push((
                    "iremote-externo",
                    p.join("iRemote Externo").join("engine").join("RustDesk.exe"),
                ));
                list.push((
                    "iremote-externo",
                    p.join("iRemote Externo").join("rustdesk.exe"),
                ));
                list.push(("rustdesk", p.join("RustDesk").join("rustdesk.exe")));
            }
        }
    }
    list
}

/// Localiza o executável do **motor RustDesk** embarcado (`engine\RustDesk.exe`) ou instalado no sistema.
/// Prioriza o motor real com `librustdesk.dll` (para suportar `--get-id`, `--password`, `--option`, `--connect`).
fn find_engine_exe() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            candidates.push(dir.join("engine").join("RustDesk.exe"));
            candidates.push(dir.join("engine").join("rustdesk.exe"));
            candidates.push(dir.join("resources").join("engine").join("RustDesk.exe"));
            candidates.push(dir.join("rustdesk-engine.exe"));
        }
        for env_key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Ok(base) = std::env::var(env_key) {
                let p = PathBuf::from(&base);
                candidates.push(p.join("iRemote").join("engine").join("RustDesk.exe"));
                candidates.push(p.join("iRemote").join("resources").join("engine").join("RustDesk.exe"));
                candidates.push(p.join("iRemote Externo").join("engine").join("RustDesk.exe"));
                candidates.push(p.join("iRemote Externo").join("engine").join("rustdesk.exe"));
                candidates.push(p.join("RustDesk").join("rustdesk.exe"));
                candidates.push(p.join("RustDesk").join("RustDesk.exe"));
            }
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn find_external_exe() -> Option<(&'static str, PathBuf)> {
    candidate_paths()
        .into_iter()
        .find(|(_, path)| path.is_file())
}

fn release_url() -> String {
    let repo = update::REPO.unwrap_or("FelipeMzero/airhand");
    format!("https://github.com/{repo}/releases/latest")
}

/// Executa um comando silenciosamente (sem abrir janela de console no Windows).
fn hidden_cmd(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Executa um comando do motor RustDesk com timeout de segurança e retorna `(sucesso, stdout, stderr)`.
fn run_engine_cli(engine: &Path, args: &[&str]) -> Result<(bool, String, String), String> {
    run_engine_cli_timeout(engine, args, Duration::from_secs(10))
}

fn run_engine_cli_timeout(
    engine: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<(bool, String, String), String> {
    use std::io::Read;
    use std::process::Stdio;

    let mut child = hidden_cmd(engine)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Falha ao executar motor externo ({}): {e}", engine.display()))?;

    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut p) = out_pipe {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut p) = err_pipe {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "Tempo esgotado ({}s) aguardando resposta do motor externo ({:?}).",
                        timeout.as_secs(),
                        args
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("Falha ao aguardar motor externo: {e}"));
            }
        }
    };

    let stdout_bytes = out_handle.join().unwrap_or_default();
    let stderr_bytes = err_handle.join().unwrap_or_default();
    let stdout = String::from_utf8_lossy(&stdout_bytes).trim().to_string();
    let stderr = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
    Ok((status.success(), stdout, stderr))
}

/// Verifica se o ID externo possui exatamente 9 dígitos numéricos válidos (sem zero à esquerda).
pub(crate) fn is_nine_digit_id(id: &str) -> bool {
    let trimmed = id.trim();
    trimmed.len() == 9
        && !trimmed.starts_with('0')
        && trimmed.chars().all(|c| c.is_ascii_digit())
}

/// Gera um novo ID externo aleatório de exatamente 9 dígitos (`100000000`..=`999999999`).
pub(crate) fn random_nine_digit_id(avoid: Option<&str>) -> String {
    for _ in 0..16 {
        let n = 100_000_000u32 + (rand::random::<u32>() % 900_000_000u32);
        let candidate = format!("{n:09}");
        if avoid != Some(candidate.as_str()) {
            return candidate;
        }
    }
    format!("{:09}", 100_000_000u32 + (rand::random::<u32>() % 900_000_000u32))
}

/// Extrai o ID numérico da saída do `--get-id` (priorizando exatamente 9 dígitos).
pub(crate) fn extract_device_id(stdout: &str) -> Option<String> {
    let lines: Vec<&str> = stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if let Some(exact) = lines.iter().find(|l| is_nine_digit_id(l)) {
        return Some((*exact).to_string());
    }
    lines
        .into_iter()
        .find(|line| line.len() >= 6 && line.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_string)
}

/// Mesmo SDDL usado pelo serviço `Airhand`: permite que usuários interativos (`IU`) iniciem/parem
/// o serviço `RustDesk` sem precisar elevar via UAC toda vez, preservando controle de SYSTEM e Administradores.
#[cfg(windows)]
const RUSTDESK_SERVICE_SDDL: &str =
    "D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCSWRPWPLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)";

/// Consulta o estado do serviço Windows `RustDesk` (`(instalado, rodando)`).
fn query_windows_service() -> (bool, bool) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let Ok(out) = Command::new("sc")
            .args(["query", "RustDesk"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return (false, false);
        };
        if !out.status.success() {
            return (false, false);
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let running = text.contains("RUNNING") || text.contains("4  RUNNING");
        (true, running)
    }
    #[cfg(not(windows))]
    {
        (false, false)
    }
}

/// Aguarda até o serviço Windows atingir o estado desejado (`want_running`), evitando falso negativo
/// enquanto o serviço ainda está em `START_PENDING` ou `STOP_PENDING`.
#[cfg(windows)]
fn wait_for_service_state(want_running: bool, timeout: Duration) -> (bool, bool) {
    let deadline = Instant::now() + timeout;
    loop {
        let state = query_windows_service();
        if state.0 && state.1 == want_running {
            return state;
        }
        if !want_running && !state.0 {
            return state;
        }
        if Instant::now() >= deadline {
            return state;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Escapa uma string literal entre aspas simples para uso seguro em scripts PowerShell.
#[cfg(windows)]
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Codifica um script PowerShell em UTF-16LE Base64 para passagem limpa via `-EncodedCommand`
/// (evita bugs de escape de aspas e argumentos vazios em `Start-Process -ArgumentList`).
#[cfg(windows)]
fn encode_ps_utf16le(script: &str) -> String {
    use base64::Engine as _;
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Verifica se o processo atual já está rodando com token elevado (Administrador).
#[cfg(windows)]
fn is_process_elevated() -> bool {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast::<c_void>()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

/// Executa um bloco PowerShell com elevação UAC (ou diretamente se o processo já for Administrador).
/// Diferencia cancelamento real do UAC (`NativeErrorCode == 1223`) de erros reais retornados pelo comando.
#[cfg(windows)]
fn run_elevated_powershell(ps_body: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    let err_path = std::env::temp_dir().join(format!(
        "iremote-uac-{}-{:08x}.err",
        std::process::id(),
        rand::random::<u32>()
    ));
    let err_q = ps_quote(&err_path.to_string_lossy());
    let inner_script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         $__errFile = {err_q}\n\
         try {{\n\
         {ps_body}\n\
         exit 0\n\
         }} catch {{\n\
           try {{ [System.IO.File]::WriteAllText($__errFile, $_.Exception.Message, [System.Text.Encoding]::UTF8) }} catch {{}}\n\
           exit 1\n\
         }}"
    );
    let encoded = encode_ps_utf16le(&inner_script);

    let output = if is_process_elevated() {
        Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
                &encoded,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Falha ao executar comando administrativo: {e}"))?
    } else {
        let encoded_q = ps_quote(&encoded);
        let outer_script = format!(
            "try {{\n\
               $p = Start-Process -FilePath 'powershell.exe' -ArgumentList @('-NoProfile','-NonInteractive','-ExecutionPolicy','Bypass','-WindowStyle','Hidden','-EncodedCommand',{encoded_q}) -Verb RunAs -WindowStyle Hidden -Wait -PassThru\n\
               if ($null -eq $p) {{ exit 1223 }}\n\
               exit $p.ExitCode\n\
             }} catch [System.ComponentModel.Win32Exception] {{\n\
               if ($_.Exception.NativeErrorCode -eq 1223) {{ exit 1223 }}\n\
               [Console]::Error.WriteLine($_.Exception.Message)\n\
               exit 1\n\
             }} catch {{\n\
               [Console]::Error.WriteLine($_.Exception.Message)\n\
               exit 1\n\
             }}"
        );
        let outer_encoded = encode_ps_utf16le(&outer_script);
        Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
                &outer_encoded,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Falha ao solicitar elevação de administrador: {e}"))?
    };

    let detail = std::fs::read_to_string(&err_path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let _ = std::fs::remove_file(&err_path);

    if output.status.success() {
        return Ok(());
    }

    let code = output.status.code().unwrap_or(1);
    if code == 1223 {
        return Err(
            "A ação exige permissão de administrador (UAC cancelado ou recusado).".into(),
        );
    }

    if let Some(msg) = detail {
        return Err(msg);
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !stderr.is_empty() {
        return Err(format!("Falha na operação administrativa: {stderr}"));
    }
    Err(format!(
        "A operação administrativa falhou (código de saída {code})."
    ))
}

/// Gera trecho PowerShell elevado que instala/repara o serviço `RustDesk`, habilita `start= auto`,
/// concede permissão de iniciar/parar para usuários interativos (`IU`) e aguarda ficar `Running`.
#[cfg(windows)]
fn ps_ensure_service_started_snippet(engine: &Path) -> String {
    let eng_q = ps_quote(&engine.to_string_lossy());
    let sddl_q = ps_quote(RUSTDESK_SERVICE_SDDL);
    format!(
        "$eng = {eng_q}\n\
         $svc = Get-Service -Name 'RustDesk' -ErrorAction SilentlyContinue\n\
         $needInstall = ($null -eq $svc)\n\
         if (-not $needInstall) {{\n\
           $wmi = Get-CimInstance -ClassName Win32_Service -Filter \"Name='RustDesk'\" -ErrorAction SilentlyContinue\n\
           if ($null -ne $wmi -and $wmi.PathName) {{\n\
             $rawPath = $wmi.PathName.Trim()\n\
             if ($rawPath.StartsWith('\"')) {{\n\
               $bin = $rawPath.Split('\"')[1]\n\
             }} else {{\n\
               $bin = ($rawPath -split ' --')[0].Trim()\n\
             }}\n\
             if (-not (Test-Path -LiteralPath $bin)) {{ $needInstall = $true }}\n\
           }}\n\
         }}\n\
         if ($needInstall) {{\n\
           & $eng '--install-service' | Out-Null\n\
           Start-Sleep -Milliseconds 900\n\
           $svc = Get-Service -Name 'RustDesk' -ErrorAction SilentlyContinue\n\
           if ($null -eq $svc) {{\n\
             $binArg = '\"' + $eng + '\" --service'\n\
             & sc.exe create RustDesk binPath= $binArg start= auto DisplayName= 'RustDesk Service' | Out-Null\n\
           }} else {{\n\
             $binArg = '\"' + $eng + '\" --service'\n\
             & sc.exe config RustDesk binPath= $binArg start= auto | Out-Null\n\
           }}\n\
         }}\n\
         & sc.exe config RustDesk start= auto | Out-Null\n\
         & sc.exe sdset RustDesk {sddl_q} | Out-Null\n\
         $svc = Get-Service -Name 'RustDesk' -ErrorAction SilentlyContinue\n\
         if ($null -eq $svc) {{ throw 'Não foi possível registrar o serviço RustDesk no Windows.' }}\n\
         if ($svc.Status -ne 'Running') {{\n\
           $startOut = (& sc.exe start RustDesk 2>&1 | Out-String).Trim()\n\
           $startCode = $LASTEXITCODE\n\
           if ($startCode -ne 0 -and $startCode -ne 1056) {{\n\
             # Tenta reconfigurar o binPath para o motor embarcado e iniciar novamente\n\
             $binArg = '\"' + $eng + '\" --service'\n\
             & sc.exe config RustDesk binPath= $binArg start= auto | Out-Null\n\
             $startOut = (& sc.exe start RustDesk 2>&1 | Out-String).Trim()\n\
             $startCode = $LASTEXITCODE\n\
             if ($startCode -ne 0 -and $startCode -ne 1056) {{\n\
               throw \"Não foi possível iniciar o serviço RustDesk (código $startCode): $startOut\"\n\
             }}\n\
           }}\n\
           $ok = $false\n\
           for ($i = 0; $i -lt 32; $i++) {{\n\
             Start-Sleep -Milliseconds 250\n\
             $svc = Get-Service -Name 'RustDesk' -ErrorAction SilentlyContinue\n\
             if ($null -ne $svc -and $svc.Status -eq 'Running') {{ $ok = $true; break }}\n\
           }}\n\
           if (-not $ok) {{\n\
             $st = if ($null -ne $svc) {{ $svc.Status.ToString() }} else {{ 'ausente' }}\n\
             throw \"O serviço RustDesk não iniciou dentro do tempo esperado (estado atual: $st).\"\n\
           }}\n\
         }}"
    )
}

/// Gera chamada PowerShell para executar `engine` com uma lista de argumentos (inclusive strings vazias `""`).
#[cfg(windows)]
fn ps_invoke_engine_line(engine: &Path, args: &[&str]) -> String {
    let eng_q = ps_quote(&engine.to_string_lossy());
    let arg_list: Vec<String> = args.iter().map(|a| ps_quote(a)).collect();
    if arg_list.is_empty() {
        format!("& {eng_q} | Out-Null")
    } else {
        format!("& {eng_q} {} | Out-Null", arg_list.join(" "))
    }
}

/// Executa um executável com elevação UAC (`runas`) no Windows e aguarda conclusão.
#[cfg(windows)]
fn run_elevated_windows(exe: &Path, args: &[&str]) -> Result<(), String> {
    let line = ps_invoke_engine_line(exe, args);
    let body = format!(
        "{line}\n\
         if ($LASTEXITCODE -ne 0) {{\n\
           throw \"O comando retornou código de erro $LASTEXITCODE.\"\n\
         }}"
    );
    run_elevated_powershell(&body)
}

/// Lê o ID externo do motor RustDesk via `RustDesk.exe --get-id`.
fn query_device_id(engine: &Path) -> Result<Option<String>, String> {
    let (ok, stdout, stderr) = run_engine_cli(engine, &["--get-id"])?;
    if let Some(id) = extract_device_id(&stdout) {
        return Ok(Some(id));
    }
    if !ok {
        let msg = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            "O motor externo não retornou um ID de 9 dígitos.".into()
        };
        return Err(msg);
    }
    Ok(None)
}

/// Tenta aplicar um novo ID de 9 dígitos no motor embarcado via `--set-id`, tratando colisão e UAC.
fn apply_new_nine_digit_id(
    engine: &Path,
    avoid: Option<&str>,
    allow_uac: bool,
) -> Result<String, String> {
    let mut last_err = String::from("Não foi possível gerar um novo ID de 9 dígitos.");
    for attempt in 0..5 {
        let candidate = random_nine_digit_id(avoid);
        match run_engine_cli(engine, &["--set-id", &candidate]) {
            Ok((ok, stdout, stderr)) => {
                let combined = format!("{stdout} {stderr}");
                let lower = combined.to_ascii_lowercase();
                if lower.contains("already used") {
                    warn!(attempt, id = %candidate, "external 9-digit ID already in use, retrying");
                    last_err = "ID sorteado já estava em uso; tentando outro…".into();
                    continue;
                }
                let needs_admin = lower.contains("administrative privileges")
                    || lower.contains("access is denied")
                    || lower.contains("installation and administrative");
                if ok && !needs_admin && !lower.contains("invalid") {
                    std::thread::sleep(Duration::from_millis(350));
                    if let Ok(Some(actual)) = query_device_id(engine)
                        && is_nine_digit_id(&actual)
                    {
                        return Ok(actual);
                    }
                    return Ok(candidate);
                }
                if allow_uac {
                    #[cfg(windows)]
                    {
                        if let Err(e) = run_elevated_windows(engine, &["--set-id", &candidate]) {
                            last_err = e;
                            // Se usuário cancelou UAC, não insistir 5 vezes no prompt!
                            return Err(last_err);
                        }
                        std::thread::sleep(Duration::from_millis(450));
                        if let Ok(Some(actual)) = query_device_id(engine)
                            && is_nine_digit_id(&actual)
                        {
                            return Ok(actual);
                        }
                        return Ok(candidate);
                    }
                }
                last_err = if !stderr.is_empty() {
                    stderr
                } else if !stdout.is_empty() {
                    stdout
                } else {
                    "Permissão de administrador necessária para alterar o ID externo.".into()
                };
                if !lower.contains("already used") {
                    break;
                }
            }
            Err(e) => {
                last_err = e;
                break;
            }
        }
    }
    Err(last_err)
}

/// Garante que o motor externo possua sempre um ID válido de exatamente 9 dígitos.
/// Se estiver ausente, com erro ou com tamanho diferente de 9 dígitos, tenta inicializar o serviço
/// e gerar automaticamente um ID de 9 dígitos.
fn ensure_nine_digit_id(engine: &Path) -> (Option<String>, Option<String>) {
    // Se o serviço está instalado mas parado, tenta subir silenciosamente ANTES de ler o ID
    // (assim o serviço já inicia o heartbeat P2P e `--get-id` lê o ID real do serviço, não do perfil local).
    let (installed, running) = query_windows_service();
    if installed && !running {
        #[cfg(windows)]
        {
            if let Ok((ok, stdout, stderr)) = run_engine_cli(Path::new("sc"), &["start", "RustDesk"])
                && (ok || stdout.contains("1056") || stderr.contains("1056"))
            {
                let _ = wait_for_service_state(true, Duration::from_millis(2500));
            }
        }
    }

    let first = query_device_id(engine);
    if let Ok(Some(ref id)) = first
        && is_nine_digit_id(id)
    {
        return (Some(id.clone()), None);
    }

    // Se ainda não há um ID de 9 dígitos válido, tenta gerar e aplicar um novo ID de 9 dígitos automaticamente.
    let existing_non_9 = first.as_ref().ok().and_then(|o| o.clone());
    match apply_new_nine_digit_id(engine, existing_non_9.as_deref(), false) {
        Ok(id) => (Some(id), None),
        Err(err) => {
            let reason = match first {
                Err(q_err) => format!("{q_err} ({err})"),
                _ => err,
            };
            (existing_non_9, Some(reason))
        }
    }
}

fn build_state_with(
    store: &ExternalStore,
    device_id: Option<String>,
    last_error: Option<String>,
) -> ExternalEngineState {
    let engine = find_engine_exe();
    let (service_installed, service_running) = query_windows_service();
    let saved_peers = store
        .peers
        .iter()
        .map(|p| ExternalPeerView {
            id: p.id.clone(),
            alias: p.alias.clone(),
            last_used: p.last_used,
            has_saved_password: p.sealed_password.is_some(),
        })
        .collect();
    ExternalEngineState {
        available: engine.is_some(),
        engine_path: engine.map(|p| p.to_string_lossy().into_owned()),
        device_id,
        service_installed,
        service_running,
        has_permanent_password: store.has_permanent_password,
        verification_method: store.verification_method.clone(),
        approve_mode: store.approve_mode.clone(),
        relay_server: store.relay_server.clone(),
        relay_key: store.relay_key.clone(),
        saved_peers,
        last_error,
    }
}

fn build_state(store: &ExternalStore) -> ExternalEngineState {
    let engine = find_engine_exe();
    let (device_id, last_error) = match engine.as_deref() {
        Some(e) => ensure_nine_digit_id(e),
        None => (None, None),
    };
    build_state_with(store, device_id, last_error)
}

/// Força a geração e aplicação de um **novo ID externo de 9 dígitos** (útil em caso de erro,
/// colisão ou quando o usuário desejar trocar o código desta máquina).
pub fn regenerate_device_id() -> Result<ExternalEngineState, String> {
    let Some(engine) = find_engine_exe() else {
        return Err(
            "Motor externo P2P não encontrado nesta instalação. Atualize ou reinstale o iRemote."
                .into(),
        );
    };

    // 1. Tenta sem elevação (se o serviço já roda ou se usuário interativo já tem permissão no SDDL).
    let (installed, mut running) = query_windows_service();
    if installed && !running {
        #[cfg(windows)]
        {
            if let Ok((ok, stdout, stderr)) = run_engine_cli(Path::new("sc"), &["start", "RustDesk"])
                && (ok || stdout.contains("1056") || stderr.contains("1056"))
            {
                (_, running) = wait_for_service_state(true, Duration::from_secs(4));
            }
        }
    }

    let prev = query_device_id(&engine).ok().flatten();
    if running
        && let Ok(new_id) = apply_new_nine_digit_id(&engine, prev.as_deref(), false)
    {
        info!(new_id = %new_id, "generated new 9-digit external access ID");
        let store = load_store();
        return Ok(build_state_with(&store, Some(new_id), None));
    }

    // 2. Se precisar de administrador, executa garantia do serviço + `--set-id` em UMA única elevação UAC.
    #[cfg(windows)]
    {
        let mut candidates = Vec::with_capacity(4);
        let mut avoid_list: Vec<String> = prev.iter().cloned().collect();
        for _ in 0..4 {
            let mut c = random_nine_digit_id(prev.as_deref());
            while avoid_list.contains(&c) {
                c = random_nine_digit_id(Some(&c));
            }
            avoid_list.push(c.clone());
            candidates.push(c);
        }
        let cands_ps: Vec<String> = candidates.iter().map(|c| ps_quote(c)).collect();
        let eng_q = ps_quote(&engine.to_string_lossy());
        let svc_snippet = ps_ensure_service_started_snippet(&engine);
        let body = format!(
            "{svc_snippet}\n\
             $eng = {eng_q}\n\
             $applied = $false\n\
             $lastMsg = ''\n\
             foreach ($cand in @({})) {{\n\
               $out = (& $eng '--set-id' $cand 2>&1 | Out-String).Trim()\n\
               $code = $LASTEXITCODE\n\
               $low = $out.ToLowerInvariant()\n\
               if ($low.Contains('already used')) {{ $lastMsg = $out; continue }}\n\
               if ($code -eq 0 -and -not $low.Contains('invalid') -and -not $low.Contains('denied') -and -not $low.Contains('administrative privileges')) {{\n\
                 $applied = $true\n\
                 break\n\
               }}\n\
               $lastMsg = if ($out) {{ $out }} else {{ \"Código de saída $code\" }}\n\
             }}\n\
             if (-not $applied) {{\n\
               throw \"Não foi possível aplicar o novo ID de 9 dígitos: $lastMsg\"\n\
             }}",
            cands_ps.join(",")
        );
        run_elevated_powershell(&body)?;
        let _ = wait_for_service_state(true, Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(450));
        let final_id = match query_device_id(&engine) {
            Ok(Some(actual)) if is_nine_digit_id(&actual) => actual,
            _ => candidates.into_iter().next().unwrap_or_else(|| random_nine_digit_id(prev.as_deref())),
        };
        info!(new_id = %final_id, "generated new 9-digit external access ID (elevated)");
        let store = load_store();
        Ok(build_state_with(&store, Some(final_id), None))
    }

    #[cfg(not(windows))]
    {
        let new_id = apply_new_nine_digit_id(&engine, prev.as_deref(), true)?;
        info!(new_id = %new_id, "generated new 9-digit external access ID");
        let store = load_store();
        Ok(build_state_with(&store, Some(new_id), None))
    }
}

/// Retorna o estado atual do motor externo (ID, serviço, senha cadastrada, peers salvos).
pub fn engine_status() -> ExternalEngineState {
    let store = load_store();
    build_state(&store)
}

/// Cadastra, altera ou remove a **senha permanente de acesso remoto** pós-instalação
/// diretamente no motor RustDesk embarcado (`--password` + `--option`).
pub fn set_remote_password(
    password: Option<String>,
    verification_method: String,
    approve_mode: String,
) -> Result<ExternalEngineState, String> {
    let vm = validate_verification_method(&verification_method)?;
    let am = validate_approve_mode(&approve_mode)?;

    let clean_pw = password
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if let Some(ref pw) = clean_pw {
        if pw.chars().count() < 6 {
            return Err("A senha de acesso remoto deve ter pelo menos 6 caracteres.".into());
        }
        if pw.contains(['\0', '\r', '\n']) {
            return Err("A senha contém caracteres inválidos.".into());
        }
    }

    let Some(engine) = find_engine_exe() else {
        return Err(
            "Motor externo P2P não encontrado nesta instalação. Atualize ou reinstale o iRemote."
                .into(),
        );
    };

    let eff_vm = if clean_pw.is_none() && vm == "use-permanent-password" {
        "use-temporary-password"
    } else {
        vm
    };
    let pw_arg = clean_pw.as_deref().unwrap_or("");
    let commands: [Vec<&str>; 4] = [
        vec!["--password", pw_arg],
        vec!["--option", "verification-method", eff_vm],
        vec!["--option", "approve-mode", am],
        vec!["--option", "temporary-password-length", "6"],
    ];

    // 1. Tenta aplicar sem elevação primeiro; se qualquer comando exigir admin, agrupa os pendentes em 1 único UAC.
    let mut pending_elevated: Vec<&[&str]> = Vec::new();
    for (idx, cmd_args) in commands.iter().enumerate() {
        let (ok, _, stderr) = run_engine_cli(&engine, cmd_args)?;
        if !ok {
            #[cfg(windows)]
            {
                if idx == 0 {
                    info!(
                        "applying external remote password via UAC elevation (service requires admin): {}",
                        stderr
                    );
                }
                pending_elevated.extend(commands[idx..].iter().map(Vec::as_slice));
                break;
            }
            #[cfg(not(windows))]
            {
                if idx == 0 {
                    return Err(format!("Falha ao configurar senha no motor externo: {stderr}"));
                }
                warn!(args = ?cmd_args, err = %stderr, "failed to set external option");
            }
        }
    }

    #[cfg(windows)]
    if !pending_elevated.is_empty() {
        let mut lines = Vec::new();
        for cmd_args in &pending_elevated {
            lines.push(ps_invoke_engine_line(&engine, cmd_args));
            lines.push(
                "if ($LASTEXITCODE -ne 0) { throw \"Falha ao aplicar configuração no motor externo (código $LASTEXITCODE).\" }".into(),
            );
        }
        run_elevated_powershell(&lines.join("\n"))?;
    }
    #[cfg(not(windows))]
    let _ = pending_elevated;

    // 2. Atualiza metadados locais (nunca grava senha em texto plano!).
    let mut store = load_store();
    store.has_permanent_password = clean_pw.is_some();
    store.verification_method = eff_vm.to_string();
    store.approve_mode = am.to_string();
    save_store(&store)?;

    info!(
        has_password = store.has_permanent_password,
        verification_method = %store.verification_method,
        approve_mode = %store.approve_mode,
        "updated post-install remote access password on external engine"
    );

    Ok(build_state(&store))
}

/// Instala, inicia ou para o serviço Windows do motor externo (`RustDesk`).
pub fn control_service(action: &str) -> Result<ExternalEngineState, String> {
    let Some(engine) = find_engine_exe() else {
        return Err("Motor externo não encontrado nesta instalação.".into());
    };
    match action {
        "install" => {
            #[cfg(windows)]
            {
                run_elevated_powershell(&ps_ensure_service_started_snippet(&engine))?;
                let (_, running) = wait_for_service_state(true, Duration::from_secs(5));
                if !running {
                    return Err(
                        "O serviço do Windows foi instalado, mas ainda não iniciou. Tente novamente em instantes."
                            .into(),
                    );
                }
            }
        }
        "start" => {
            #[cfg(windows)]
            {
                let (installed, running) = query_windows_service();
                if running {
                    return Ok(engine_status());
                }
                let mut started_without_uac = false;
                if installed
                    && let Ok((ok, stdout, stderr)) =
                        run_engine_cli(Path::new("sc"), &["start", "RustDesk"])
                    && (ok || stdout.contains("1056") || stderr.contains("1056"))
                {
                    let (_, now_running) = wait_for_service_state(true, Duration::from_secs(5));
                    started_without_uac = now_running;
                }
                if !started_without_uac {
                    run_elevated_powershell(&ps_ensure_service_started_snippet(&engine))?;
                    let (_, now_running) = wait_for_service_state(true, Duration::from_secs(5));
                    if !now_running {
                        return Err(
                            "O serviço do Windows não permaneceu ativo após a inicialização.".into(),
                        );
                    }
                }
            }
        }
        "stop" => {
            #[cfg(windows)]
            {
                let (installed, running) = query_windows_service();
                if !installed || !running {
                    return Ok(engine_status());
                }
                let mut stopped_without_uac = false;
                if let Ok((ok, stdout, stderr)) =
                    run_engine_cli(Path::new("sc"), &["stop", "RustDesk"])
                    && (ok || stdout.contains("1062") || stderr.contains("1062"))
                {
                    let (_, still_running) = wait_for_service_state(false, Duration::from_secs(5));
                    stopped_without_uac = !still_running;
                }
                if !stopped_without_uac {
                    let stop_body = "\
                        $out = (& sc.exe stop RustDesk 2>&1 | Out-String).Trim()\n\
                        $code = $LASTEXITCODE\n\
                        if ($code -ne 0 -and $code -ne 1062) {\n\
                          throw \"Não foi possível parar o serviço RustDesk (código $code): $out\"\n\
                        }";
                    run_elevated_powershell(stop_body)?;
                    let _ = wait_for_service_state(false, Duration::from_secs(5));
                }
            }
        }
        other => return Err(format!("Ação de serviço desconhecida: {other}")),
    }
    let _ = engine;
    Ok(engine_status())
}

/// Configura o servidor externo opcional (vazio = rede pública P2P RustDesk sem servidor próprio).
pub fn set_relay_server(
    rendezvous_server: String,
    key: String,
) -> Result<ExternalEngineState, String> {
    let Some(engine) = find_engine_exe() else {
        return Err("Motor externo não encontrado nesta instalação.".into());
    };
    let srv = rendezvous_server.trim().to_string();
    let k = key.trim().to_string();
    let opts = [
        ("custom-rendezvous-server", srv.as_str()),
        ("key", k.as_str()),
    ];
    let mut pending_elevated: Vec<(&str, &str)> = Vec::new();
    for (idx, &(opt, val)) in opts.iter().enumerate() {
        let (ok, _, _) = run_engine_cli(&engine, &["--option", opt, val])?;
        if !ok {
            #[cfg(windows)]
            {
                pending_elevated.extend_from_slice(&opts[idx..]);
                break;
            }
        }
    }
    #[cfg(windows)]
    if !pending_elevated.is_empty() {
        let mut lines = Vec::new();
        for (opt, val) in &pending_elevated {
            lines.push(ps_invoke_engine_line(&engine, &["--option", opt, val]));
            lines.push(
                "if ($LASTEXITCODE -ne 0) { throw \"Falha ao configurar servidor externo (código $LASTEXITCODE).\" }".into(),
            );
        }
        run_elevated_powershell(&lines.join("\n"))?;
    }
    #[cfg(not(windows))]
    let _ = pending_elevated;

    let mut store = load_store();
    store.relay_server = srv;
    store.relay_key = k;
    save_store(&store)?;
    Ok(build_state(&store))
}

/// Sincroniza tema (claro/escuro/sistema) e idioma do iRemote no motor RustDesk embarcado
/// para que as janelas de sessão tenham a mesma aparência e idioma do iRemote.
pub fn sync_appearance(theme_code: Option<&str>, lang_code: Option<&str>) {
    let Some(engine) = find_engine_exe() else {
        return;
    };
    if let Some(theme) = theme_code {
        let rd_theme = match theme {
            "dark" => "dark",
            "light" => "light",
            _ => "system",
        };
        let _ = run_engine_cli(&engine, &["--option", "theme", rd_theme]);
    }
    if let Some(lang) = lang_code {
        let rd_lang = match lang {
            "pt" => "ptbr",
            "zh" => "cn",
            _ => "en",
        };
        let _ = run_engine_cli(&engine, &["--option", "lang", rd_lang]);
    }
    // Aparência limpa e teclado/área de transferência ativos na sessão remota
    let _ = run_engine_cli(&engine, &["--option", "show-monitors-toolbar", "Y"]);
    let _ = run_engine_cli(&engine, &["--option", "view-style", "shrink"]);
    let _ = run_engine_cli(&engine, &["--option", "enable-keyboard", "Y"]);
    let _ = run_engine_cli(&engine, &["--option", "enable-clipboard", "Y"]);
}

/// Aplica o preset de qualidade escolhido na UI do iRemote no motor RustDesk antes da sessão.
fn apply_quality_preset(engine: &Path, quality: Option<&str>) {
    let Some(q) = quality.map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };
    let rd_quality = match q {
        "saver" => "low",
        "balanced" => "balanced",
        "smooth" | "hd" | "native" => "best",
        _ => "balanced",
    };
    let _ = run_engine_cli(engine, &["--option", "image-quality", rd_quality]);
}

/// No Windows, renomeia silenciosamente janelas de sessão do motor embarcado para exibir
/// "iRemote Externo" em vez de "RustDesk" na barra de título e barra de tarefas.
#[cfg(windows)]
fn rebrand_session_window(pid: u32, peer_label: String) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GW_HWNDNEXT, GetTopWindow, GetWindow, GetWindowTextW, GetWindowThreadProcessId,
        SetWindowTextW,
    };
    use windows::core::HSTRING;

    std::thread::spawn(move || {
        for _ in 0..24 {
            std::thread::sleep(Duration::from_millis(350));
            let Ok(mut hwnd) = (unsafe { GetTopWindow(None) }) else {
                continue;
            };
            let mut renamed = false;
            let mut guard = 0usize;
            while !hwnd.0.is_null() && guard < 4096 {
                guard += 1;
                let mut win_pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(hwnd, Some(&mut win_pid));
                }
                if win_pid == pid {
                    let mut buf = [0u16; 512];
                    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
                    if len > 0 {
                        let title = String::from_utf16_lossy(&buf[..len as usize]);
                        if title.contains("RustDesk") {
                            let new_title = title.replace("RustDesk", "iRemote");
                            let _ = unsafe { SetWindowTextW(hwnd, &HSTRING::from(new_title)) };
                            renamed = true;
                        } else if title.eq_ignore_ascii_case("rustdesk") || title == peer_label {
                            let new_title = format!("{peer_label} — iRemote");
                            let _ = unsafe { SetWindowTextW(hwnd, &HSTRING::from(new_title)) };
                            renamed = true;
                        }
                    }
                }
                hwnd = match unsafe { GetWindow(hwnd, GW_HWNDNEXT) } {
                    Ok(next) => next,
                    Err(_) => break,
                };
            }
            if renamed {
                // Faz mais 2 passagens curtas caso o Flutter atualize o título após autenticar
                std::thread::sleep(Duration::from_millis(900));
            }
        }
    });
}

/// Conecta a uma máquina remota pelo motor externo usando o mesmo método de conexão do iRemote
/// (ID/IP + Senha de acesso remoto / Pedir aceite / Código temporário 6 dígitos + cofre DPAPI).
fn strip_host_port(target: &str) -> &str {
    let trimmed = target.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            return &rest[..end];
        }
    }
    if trimmed.matches(':').count() == 1 {
        if let Some((host, port)) = trimmed.rsplit_once(':') {
            if port.chars().all(|c| c.is_ascii_digit()) {
                return host;
            }
        }
    }
    trimmed
}

fn is_self_external_target(engine: &Path, clean_id: &str) -> bool {
    let host_part = strip_host_port(clean_id).to_ascii_lowercase();
    if host_part == "localhost"
        || host_part == "127.0.0.1"
        || host_part == "::1"
        || host_part == "0.0.0.0"
        || host_part.starts_with("127.")
    {
        return true;
    }
    let own_host = crate::sysinfo::host_identity().0.trim().to_ascii_lowercase();
    if !own_host.is_empty()
        && (host_part == own_host || host_part.starts_with(&format!("{own_host}.")))
    {
        return true;
    }
    if let Ok(host) = std::env::var("COMPUTERNAME") {
        let h = host.trim().to_ascii_lowercase();
        if !h.is_empty() && (host_part == h || host_part.starts_with(&format!("{h}."))) {
            return true;
        }
    }
    if airhand_link::direct::local_ips()
        .iter()
        .any(|ip| ip.trim().eq_ignore_ascii_case(&host_part))
    {
        return true;
    }
    if let Ok(Some(own_id)) = query_device_id(engine) {
        if sanitize_peer_id(&own_id) == clean_id {
            return true;
        }
    }
    false
}

pub fn connect_peer(req: ExternalConnectRequest) -> Result<ExternalEngineState, String> {
    let Some(engine) = find_engine_exe() else {
        return Err("Motor externo não encontrado nesta instalação.".into());
    };
    let clean_id = sanitize_peer_id(&req.peer_id);
    if clean_id.is_empty() {
        return Err("Informe um ID externo ou endereço IP válido.".into());
    }
    if is_self_external_target(&engine, &clean_id) {
        return Err("Você não pode buscar ou conectar na própria estação.".into());
    }

    // Aplica o preset de qualidade escolhido na UI do iRemote antes de abrir a sessão.
    apply_quality_preset(&engine, req.quality.as_deref());

    let mut store = load_store();
    let existing = store.peers.iter().find(|p| p.id == clean_id);

    // Resolve a senha conforme o modo escolhido (igual ao iRemote Local!)
    let effective_password: Option<String> = match req.auth_mode.as_str() {
        "consent" => None,
        "temporary" => req
            .password
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        _ => {
            // Modo "password": prioridade = digitada > salva do peer (DPAPI) > padrão salva (DPAPI)
            req.password
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    existing
                        .and_then(|p| p.sealed_password.as_deref())
                        .and_then(|sealed| {
                            config::secret::open_bytes(
                                sealed,
                                config::secret::Kind::ExternalPeerPassword,
                            )
                            .ok()
                        })
                        .and_then(|raw| String::from_utf8(raw).ok())
                        .filter(|s| !s.is_empty())
                })
                .or_else(|| {
                    if req.use_default_password {
                        config::load_saved_unattended_password()
                    } else {
                        None
                    }
                })
        }
    };

    // Inicia a sessão remota no motor P2P embarcado com identidade iRemote.
    let mut cmd = Command::new(&engine);
    cmd.env("RUSTDESK_APPNAME", "iRemote");
    if req.mode == "file-transfer" {
        cmd.arg("--file-transfer").arg(&clean_id);
    } else {
        cmd.arg("--connect").arg(&clean_id);
    }
    if let Some(ref pw) = effective_password {
        cmd.arg("--password").arg(pw);
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("Falha ao iniciar sessão externa: {e}"))?;

    #[cfg(windows)]
    rebrand_session_window(child.id(), clean_id.clone());
    #[cfg(not(windows))]
    let _ = child;

    // Atualiza histórico "Meus Dispositivos" e cofre DPAPI do peer.
    if req.save_device {
        let new_sealed = if req.save_password && req.auth_mode == "password" {
            effective_password.as_deref().and_then(|pw| {
                config::secret::seal_bytes(
                    pw.as_bytes(),
                    config::secret::Kind::ExternalPeerPassword,
                )
                .ok()
            })
        } else {
            None
        };
        let clean_alias = req
            .alias
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        if let Some(pos) = store.peers.iter().position(|p| p.id == clean_id) {
            let mut item = store.peers.remove(pos);
            item.last_used = now_millis();
            if clean_alias.is_some() {
                item.alias = clean_alias;
            }
            if new_sealed.is_some() {
                item.sealed_password = new_sealed;
            }
            store.peers.insert(0, item);
        } else {
            store.peers.insert(
                0,
                StoredPeer {
                    id: clean_id.clone(),
                    alias: clean_alias,
                    last_used: now_millis(),
                    sealed_password: new_sealed,
                },
            );
            store.peers.truncate(50);
        }
        save_store(&store)?;
    }

    info!(peer_id = %clean_id, mode = %req.mode, auth_mode = %req.auth_mode, "launched external remote session");
    Ok(build_state(&store))
}

/// Gerencia os dispositivos externos salvos (renomear, cadastrar/remover senha DPAPI, excluir, limpar tudo).
pub fn manage_peer(req: ExternalPeerManageRequest) -> Result<ExternalEngineState, String> {
    let mut store = load_store();
    match req.action.as_str() {
        "clearAll" => {
            store.peers.clear();
        }
        "remove" => {
            if let Some(id) = req.peer_id.as_deref().map(sanitize_peer_id) {
                store.peers.retain(|p| p.id != id);
            }
        }
        "rename" => {
            if let Some(id) = req.peer_id.as_deref().map(sanitize_peer_id)
                && let Some(p) = store.peers.iter_mut().find(|p| p.id == id)
            {
                p.alias = req
                    .alias
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
        }
        "setPassword" => {
            let id = req
                .peer_id
                .as_deref()
                .map(sanitize_peer_id)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Informe o ID do dispositivo.".to_string())?;
            let pw = req
                .password
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Informe a senha para cadastrar.".to_string())?;
            let sealed = config::secret::seal_bytes(
                pw.as_bytes(),
                config::secret::Kind::ExternalPeerPassword,
            )
            .map_err(|e| format!("Falha ao criptografar senha com DPAPI: {e}"))?;
            if let Some(p) = store.peers.iter_mut().find(|p| p.id == id) {
                p.sealed_password = Some(sealed);
            } else {
                store.peers.insert(
                    0,
                    StoredPeer {
                        id,
                        alias: req
                            .alias
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string),
                        last_used: now_millis(),
                        sealed_password: Some(sealed),
                    },
                );
            }
        }
        "clearPassword" => {
            if let Some(id) = req.peer_id.as_deref().map(sanitize_peer_id)
                && let Some(p) = store.peers.iter_mut().find(|p| p.id == id)
            {
                p.sealed_password = None;
            }
        }
        other => return Err(format!("Ação inválida: {other}")),
    }
    save_store(&store)?;
    Ok(build_state(&store))
}

// ───────────────────────────── Compatibilidade com iRemote Local ─────────────────────────────

/// Verifica se o iRemote Externo (ou RustDesk) está instalado neste computador.
pub fn status() -> ExternalAppStatus {
    match find_external_exe() {
        Some((variant, path)) => ExternalAppStatus {
            installed: true,
            path: Some(path.to_string_lossy().into_owned()),
            variant: Some(variant),
            release_url: release_url(),
        },
        None => ExternalAppStatus {
            installed: false,
            path: None,
            variant: None,
            release_url: release_url(),
        },
    }
}

/// Abre o aplicativo iRemote Externo instalado, opcionalmente passando um ID remoto.
pub fn launch(peer_id: Option<String>) -> Result<(), String> {
    let Some((variant, exe)) = find_external_exe() else {
        return Err("iRemote Externo não está instalado neste computador.".to_string());
    };
    let mut cmd = Command::new(&exe);
    if let Some(id) = peer_id.as_deref().map(sanitize_peer_id).filter(|s| !s.is_empty()) {
        cmd.arg("--connect").arg(id);
    }
    cmd.spawn()
        .map_err(|e| format!("Falha ao iniciar {variant} ({}): {e}", exe.display()))?;
    info!(variant, path = %exe.display(), "launched external remote app");
    Ok(())
}

/// Baixa e executa o instalador único híbrido do **iRemote** (`iRemote_<ver>_x64-setup.exe`)
/// direto do último Release do GitHub (`FelipeMzero/airhand`), validando o hash SHA-256 antes de
/// executar (instala o iRemote ou atualiza in-place caso já esteja instalado).
pub fn install_latest() -> Result<String, String> {
    let repo = update::REPO.unwrap_or("FelipeMzero/airhand");
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .user_agent(format!("iRemote/{}", crate::config::VERSION))
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent();

    let mut resp = agent
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(|e| format!("Não foi possível consultar o GitHub Releases: {e}"))?;
    let body = resp
        .body_mut()
        .with_config()
        .limit(4 << 20)
        .read_to_string()
        .map_err(|e| format!("Falha ao ler resposta do GitHub: {e}"))?;
    let gh: update::GhRelease = serde_json::from_str(&body)
        .map_err(|e| format!("Resposta inválida do GitHub Releases: {e}"))?;

    let prefix = format!("https://github.com/{repo}/releases/download/");
    let asset = gh
        .assets
        .iter()
        .find(|a| {
            a.name.starts_with("iRemote_")
                && a.name.ends_with("_x64-setup.exe")
                && a.browser_download_url.starts_with(&prefix)
        })
        .ok_or_else(|| {
            format!(
                "O release {} ainda não possui o instalador único iRemote (.exe). Abra a página de Releases para baixar.",
                gh.tag_name
            )
        })?;

    // Obtém SHA-256 esperado (digest da API do GitHub ou SHA256SUMS.txt).
    let expected_hex: Option<String> = asset
        .digest
        .as_deref()
        .and_then(|d| d.trim().strip_prefix("sha256:"))
        .map(|s| s.to_ascii_lowercase())
        .or_else(|| {
            let sums_asset = gh.assets.iter().find(|a| {
                a.name == "SHA256SUMS.txt" && a.browser_download_url.starts_with(&prefix)
            })?;
            let mut r = agent.get(&sums_asset.browser_download_url).call().ok()?;
            let text = r.body_mut().with_config().limit(1 << 20).read_to_string().ok()?;
            update::sum_of(&text, &asset.name).map(|b| airhand_link::secure::hex(&b))
        });

    let Some(expected_hex) = expected_hex else {
        return Err("SHA-256 do instalador iRemote ausente no Release; download bloqueado por segurança.".into());
    };

    let dir = std::env::temp_dir().join(format!("iremote-setup-{:016x}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("Falha ao criar pasta temporária: {e}"))?;
    let dest = dir.join(&asset.name);

    let dl = agent
        .get(&asset.browser_download_url)
        .call()
        .map_err(|e| format!("Falha ao baixar {}: {e}", asset.name))?;
    let mut reader = dl.into_body().into_reader();
    let mut file =
        std::fs::File::create(&dest).map_err(|e| format!("Falha ao salvar instalador: {e}"))?;
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Download interrompido: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])
            .map_err(|e| format!("Erro ao gravar arquivo: {e}"))?;
    }
    file.sync_all().map_err(|e| format!("Erro ao sincronizar arquivo: {e}"))?;
    drop(file);

    let got_hex = airhand_link::secure::hex(&hasher.finalize());
    if got_hex != expected_hex {
        let _ = std::fs::remove_dir_all(&dir);
        warn!("iRemote setup SHA-256 mismatch");
        return Err("Arquivo corrompido: o SHA-256 não confere com o Release oficial.".into());
    }

    Command::new(&dest)
        .spawn()
        .map_err(|e| format!("Falha ao executar instalador do iRemote: {e}"))?;
    Ok(gh.tag_name)
}

/// Executa diagnóstico rápido de rede (DNS + Relay + Descoberta LAN + IPs locais).
pub async fn diagnose(lan_direct_port: Option<u16>) -> NetworkDiagnostics {
    let link = crate::config::watch_link().borrow().clone();
    let server = link.server.clone();
    let local_ips = tokio::task::spawn_blocking(airhand_link::direct::local_ips)
        .await
        .unwrap_or_default();

    // Testa resolução DNS e alcançabilidade básica UDP/TCP para o servidor configurado.
    let started = Instant::now();
    let resolved = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::lookup_host(server.as_str()),
    )
    .await
    .ok()
    .and_then(|r| r.ok())
    .and_then(|mut it| it.next());

    let (relay_reachable, relay_rtt_ms) = if let Some(addr) = resolved {
        let ok = tokio::task::spawn_blocking(move || {
            let bind_addr = match addr.ip() {
                IpAddr::V4(_) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
                IpAddr::V6(_) => SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, 0)),
            };
            UdpSocket::bind(bind_addr)
                .and_then(|s| s.connect(addr))
                .is_ok()
        })
        .await
        .unwrap_or(false);
        (ok, Some(started.elapsed().as_millis() as u64))
    } else {
        (false, None)
    };

    let lan_peers = airhand_link::lan::discover("", Duration::from_millis(450)).await;

    NetworkDiagnostics {
        server,
        relay_resolved: resolved.map(|a| a.to_string()),
        relay_reachable,
        relay_rtt_ms,
        lan_discovery_port: airhand_link::lan::DISCOVERY_PORT,
        lan_direct_port,
        lan_peers_found: lan_peers.len(),
        local_ips,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_digit_id_validation_and_generation() {
        assert!(is_nine_digit_id("121415100"));
        assert!(is_nine_digit_id("999999999"));
        assert!(!is_nine_digit_id("012345678"));
        assert!(!is_nine_digit_id("12345678"));
        assert!(!is_nine_digit_id("1234567890"));
        assert!(!is_nine_digit_id("12345a789"));

        let prev = "121415100";
        for _ in 0..20 {
            let id = random_nine_digit_id(Some(prev));
            assert!(is_nine_digit_id(&id), "generated invalid 9-digit id: {id}");
            assert_ne!(id, prev);
        }

        assert_eq!(extract_device_id("info\n121415100\n"), Some("121415100".into()));
        assert_eq!(extract_device_id("1234567890\n987654321\n"), Some("987654321".into()));
        assert_eq!(extract_device_id("no digits here"), None);
    }

    #[cfg(windows)]
    #[test]
    fn powershell_quoting_and_utf16le_encoding() {
        assert_eq!(ps_quote("Hosp1t's@hrmj"), "'Hosp1t''s@hrmj'");
        assert_eq!(ps_quote(""), "''");
        let line = ps_invoke_engine_line(Path::new(r"C:\Program Files\iRemote\engine\RustDesk.exe"), &["--password", ""]);
        assert_eq!(
            line,
            "& 'C:\\Program Files\\iRemote\\engine\\RustDesk.exe' '--password' '' | Out-Null"
        );
        // "ok" em UTF-16LE = [0x6f, 0x00, 0x6b, 0x00] -> base64 "bwBrAA=="
        assert_eq!(encode_ps_utf16le("ok"), "bwBrAA==");
    }
}
