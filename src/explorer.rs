use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

const EXPLORER_HTML: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>MicroChain Explorer</title>
<style>
*{margin:0;padding:0;box-sizing:border-box}
body{font-family:monospace;background:#0a0a0a;color:#00ff41;padding:20px}
h1{color:#00ff41;border-bottom:1px solid #00ff41;padding-bottom:10px;margin-bottom:20px}
.container{max-width:900px;margin:0 auto}
.card{background:#111;border:1px solid #333;padding:15px;margin:10px 0;border-radius:4px}
.card h2{color:#00cc33;font-size:14px;margin-bottom:10px}
.stat{display:flex;justify-content:space-between;padding:5px 0;border-bottom:1px solid #222}
.stat:last-child{border-bottom:none}
.label{color:#888}
.value{color:#00ff41}
button{background:#00ff41;color:#000;border:none;padding:8px 16px;cursor:pointer;font-family:monospace;font-weight:bold;margin:5px}
button:hover{background:#00cc33}
input{background:#1a1a1a;color:#00ff41;border:1px solid #333;padding:8px;font-family:monospace;width:200px}
#blocks,#accounts{max-height:400px;overflow-y:auto}
table{width:100%;border-collapse:collapse}
th,td{text-align:left;padding:8px;border-bottom:1px solid #222}
th{color:#00cc33}
.error{color:#ff4141}
</style>
</head>
<body>
<div class="container">
<h1>MicroChain Explorer</h1>
<div class="card">
<h2>Chain Status</h2>
<div id="status">Loading...</div>
</div>
<div class="card">
<h2>Latest Blocks</h2>
<button onclick="loadBlocks()">Refresh</button>
<div id="blocks">Loading...</div>
</div>
<div class="card">
<h2>Block Details</h2>
<input type="number" id="blockHeight" placeholder="Block height" min="0">
<button onclick="loadBlock()">View Block</button>
<div id="blockDetail"></div>
</div>
<div class="card">
<h2>Account Lookup</h2>
<input type="text" id="accountAddr" placeholder="Address (hex)">
<button onclick="loadAccount()">View Account</button>
<div id="accountDetail"></div>
</div>
<div class="card">
<h2>Peers</h2>
<button onclick="loadPeers()">Refresh</button>
<div id="peers">Loading...</div>
</div>
</div>
<script>
function rpc(method,params){return fetch('/',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({method,params})}).then(r=>r.json())}
function renderStats(s){return '<div class="stat"><span class="label">Chain ID</span><span class="value">'+s.chain_id+'</span></div><div class="stat"><span class="label">Height</span><span class="value">'+s.height+'</span></div><div class="stat"><span class="label">Tip Hash</span><span class="value" style="font-size:10px">'+s.tip_hash+'</span></div><div class="stat"><span class="label">Validators</span><span class="value">'+s.validators+'</span></div><div class="stat"><span class="label">Accounts</span><span class="value">'+s.accounts+'</span></div>'}
function loadStatus(){rpc('get_status',{}).then(d=>{document.getElementById('status').innerHTML=renderStats(d)}).catch(e=>{document.getElementById('status').innerHTML='<span class="error">Error loading status</span>'})}
function loadBlocks(){let h=0;rpc('get_status',{}).then(s=>{h=s.height;let html='<table><tr><th>Height</th><th>Hash</th><th>Validator</th><th>Txs</th></tr>';let proms=[];for(let i=h;i>=Math.max(0,h-10);i--){proms.push(rpc('get_block',{height:i}))}return Promise.all(proms)}).then(blocks=>{let html='<table><tr><th>Height</th><th>Hash</th><th>Validator</th><th>Txs</th></tr>';blocks.forEach(b=>{if(!b.error)html+='<tr><td>'+b.height+'</td><td style="font-size:10px">'+b.hash.substring(0,16)+'...</td><td style="font-size:10px">'+b.validator.substring(0,16)+'...</td><td>'+b.transactions+'</td></tr>'});html+='</table>';document.getElementById('blocks').innerHTML=html})}
function loadBlock(){let h=document.getElementById('blockHeight').value||0;rpc('get_block',{height:parseInt(h)}).then(d=>{if(d.error){document.getElementById('blockDetail').innerHTML='<span class="error">'+d.error+'</span>';return}let html='<div class="stat"><span class="label">Hash</span><span class="value" style="font-size:10px">'+d.hash+'</span></div><div class="stat"><span class="label">Height</span><span class="value">'+d.height+'</span></div><div class="stat"><span class="label">Previous</span><span class="value" style="font-size:10px">'+d.previous_hash+'</span></div><div class="stat"><span class="label">State Root</span><span class="value" style="font-size:10px">'+d.state_root+'</span></div><div class="stat"><span class="label">Timestamp</span><span class="value">'+d.timestamp+'</span></div><div class="stat"><span class="label">Validator</span><span class="value" style="font-size:10px">'+d.validator+'</span></div><div class="stat"><span class="label">Transactions</span><span class="value">'+d.transactions+'</span></div>';document.getElementById('blockDetail').innerHTML=html})}
function loadAccount(){let a=document.getElementById('accountAddr').value;rpc('get_account',{address:a}).then(d=>{if(d.error){document.getElementById('accountDetail').innerHTML='<span class="error">'+d.error+'</span>';return}let html='<div class="stat"><span class="label">Address</span><span class="value" style="font-size:10px">'+d.address+'</span></div><div class="stat"><span class="label">Balance</span><span class="value">'+d.balance+'</span></div><div class="stat"><span class="label">Nonce</span><span class="value">'+d.nonce+'</span></div>';document.getElementById('accountDetail').innerHTML=html})}
function loadPeers(){rpc('get_peers',{}).then(d=>{let html='';if(d.peers&&d.peers.length>0){d.peers.forEach(p=>{html+='<div class="stat"><span class="value">'+p+'</span></div>'})}else{html='<div class="stat"><span class="label">No peers connected</span></div>'}document.getElementById('peers').innerHTML=html})}
loadStatus();loadBlocks();
</script>
</body>
</html>"#;

pub fn start_explorer_server(port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind(format!("127.0.0.1:{}", port))?;
    println!("Explorer server listening on http://127.0.0.1:{}/", port);

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                std::thread::spawn(move || {
                    handle_explorer_request(stream);
                });
            }
            Err(e) => {
                eprintln!("Explorer connection error: {}", e);
            }
        }
    }
    Ok(())
}

fn handle_explorer_request(mut stream: std::net::TcpStream) {
    let reader = BufReader::new(stream.try_clone().unwrap());
    let mut first_line = String::new();
    let mut content_length = 0;
    let mut _headers_done = false;
    let mut is_get = false;

    for line in reader.lines() {
        match line {
            Ok(line) => {
                if first_line.is_empty() {
                    first_line = line.clone();
                    is_get = line.starts_with("GET ");
                }
                if line.to_lowercase().starts_with("content-length:") {
                    content_length = line[15..].trim().parse().unwrap_or(0);
                }
                if line.is_empty() {
                    _headers_done = true;
                    break;
                }
            }
            Err(_) => break,
        }
    }

    if is_get && first_line.contains("/") && !first_line.contains("api") {
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
            EXPLORER_HTML.len()
        );
        stream.write_all(header.as_bytes()).ok();
        stream.write_all(EXPLORER_HTML.as_bytes()).ok();
        stream.flush().ok();
        return;
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 && content_length <= 1024 * 1024 {
        stream.read_exact(&mut body).ok();
    }

    let body_str = String::from_utf8_lossy(&body);
    let response = crate::rpc::handle_request(&body_str);
    let response_bytes = response.as_bytes();

    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        response_bytes.len()
    );
    stream.write_all(header.as_bytes()).ok();
    stream.write_all(response_bytes).ok();
    stream.flush().ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_explorer_html() {
        assert!(EXPLORER_HTML.contains("MicroChain Explorer"));
        assert!(EXPLORER_HTML.contains("loadStatus"));
    }
}
