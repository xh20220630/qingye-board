use super::DbProfile;
use crate::app::db_engines::QueryOutcome;
use std::{
    io::Write,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
};

// Keep SQL and credentials out of the PowerShell command line and script text.
const QUERY: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$p = [Console]::In.ReadToEnd() | ConvertFrom-Json
try {
    if ($p.kind -eq 'sqlserver') {
        $cfg = [System.Data.SqlClient.SqlConnectionStringBuilder]::new()
        $cfg['Data Source'] = 'tcp:' + $p.host + ',' + $p.port
        $cfg['Connect Timeout'] = 12
        $cfg['User ID'] = $p.username
        $cfg['Password'] = $p.password
        if ($p.database) { $cfg['Initial Catalog'] = $p.database }
        $conn = [System.Data.SqlClient.SqlConnection]::new($cfg.ConnectionString)
    } else {
        $driver = Get-OdbcDriver -Platform '64-bit' | Where-Object { $_.Name -like 'Oracle in *' } | Select-Object -First 1
        if (!$driver) { throw 'Oracle Instant Client ODBC (64-bit) is required.' }
        $cfg = [System.Data.Odbc.OdbcConnectionStringBuilder]::new()
        $cfg['Driver'] = $driver.Name
        $cfg['DBQ'] = '//' + $p.host + ':' + $p.port + '/' + $p.database
        $cfg['UID'] = $p.username
        $cfg['PWD'] = $p.password
        $conn = [System.Data.Odbc.OdbcConnection]::new($cfg.ConnectionString)
    }
    $conn.Open()
    $cmd = $conn.CreateCommand()
    $cmd.CommandText = $p.sql
    $cmd.CommandTimeout = 45
    
if ($p.edits) {
    $tx=$conn.BeginTransaction()
    $cmd.Transaction=$tx
    try {
        $ms=$p.kind -eq 'sqlserver'
        function Quote-Column([string]$n) {
            if ($ms) { return '['+$n.Replace(']',']]')+']' }
            return '"'+$n.Replace('"','""')+'"'
        }
        function Bind-Text([string]$v) {
            $param=$cmd.CreateParameter()
            $param.ParameterName='@v'+$cmd.Parameters.Count
            $param.Value=$v
            [void]$cmd.Parameters.Add($param)
            if ($ms) { return $param.ParameterName }
            return '?'
        }
        $tableParam=Bind-Text $p.table
        if ($ms) {
            $cmd.CommandText="SELECT c.column_name FROM information_schema.table_constraints t JOIN information_schema.key_column_usage c ON t.constraint_schema=c.constraint_schema AND t.constraint_name=c.constraint_name WHERE t.constraint_type='PRIMARY KEY' AND t.table_schema=SCHEMA_NAME() AND t.table_name=$tableParam ORDER BY c.ordinal_position"
        } else {
            $cmd.CommandText="SELECT cc.column_name FROM user_constraints c JOIN user_cons_columns cc ON c.constraint_name=cc.constraint_name WHERE c.constraint_type='P' AND c.table_name=? ORDER BY cc.position"
        }
        $reader=$cmd.ExecuteReader()
        $keys=@()
        while ($reader.Read()) {
            $i=[array]::IndexOf([object[]]$p.names,[string]$reader[0])
            if ($i -lt 0) {throw "Missing primary key column"}
            $keys+=$i
        }
        $reader.Dispose()
        $reader=$null
        if (!$keys.Count) {throw "The table needs a primary key"}
        $target=Quote-Column $p.table
        foreach ($e in $p.edits) {
            $col=[int]$e.column
            if ($keys -contains $col) {throw "Cannot edit a primary key"}
            $cmd.Parameters.Clear()
            $field=Quote-Column $p.names[$col]
            $value=Bind-Text $e.text
            $conditions=@()
            foreach($n in ($keys+@($col))) {
                $name=Quote-Column $p.names[$n]
                $old=Bind-Text $e.original[$n]
                $conditions+="$name = $old"
            }
            $cmd.CommandText="UPDATE $target SET $field=$value WHERE "+($conditions -join ' AND ')
            if ($cmd.ExecuteNonQuery() -ne 1) { throw "Conflicting update, refresh and retry" }
        }
        $tx.Commit()
        [Console]::Write((ConvertTo-Json -InputObject @{columns=@();rows=@();changed=$p.edits.Count} -Compress))
        return
    } catch { $tx.Rollback(); throw } finally { $tx.Dispose() }
}
$reader = $cmd.ExecuteReader()
    $columns = @()
    for ($i=0; $i -lt $reader.FieldCount; $i++) { $columns += $reader.GetName($i) }
    $rows = [Collections.Generic.List[object]]::new()
    while ($rows.Count -lt 2000 -and $reader.Read()) {
        $row = [string[]]::new($reader.FieldCount)
        for ($i=0; $i -lt $reader.FieldCount; $i++) {
            $val = $reader.GetValue($i)
            if ($val -is [byte[]]) { $row[$i] = '<blob ' + $val.Length + ' bytes>' }
            else { $row[$i] = [string]$val }
        }
        $rows.Add($row)
    }
    $result = @{ columns=$columns; rows=$rows; changed=$reader.RecordsAffected }
    [Console]::Write((ConvertTo-Json -InputObject $result -Depth 5 -Compress))
} catch {
    [Console]::Error.Write($_.Exception.Message)
    exit 1
} finally {
    if ($reader) { $reader.Dispose() }
    if ($cmd) { $cmd.Dispose() }
    if ($conn) { $conn.Dispose() }
}
"#;

#[derive(serde::Deserialize)]
struct Data {
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
    changed: i64,
}

pub(in crate::app) fn batch(
    p: &DbProfile,
    table: &str,
    names: &[String],
    edits: &[crate::app::db_grid::Change],
) -> Result<(), String> {
    execute(p, "", table, names, edits).map(|_| ())
}

pub(in crate::app) fn run(p: &DbProfile, sql: &str) -> Result<QueryOutcome, String> {
    execute(p, sql, "", &[], &[])
}
fn execute(
    p: &DbProfile,
    sql: &str,
    table: &str,
    names: &[String],
    edits: &[crate::app::db_grid::Change],
) -> Result<QueryOutcome, String> {
    let link = crate::app::db_transport::Link::open(p)?;
    let p = &link.target;
    if !matches!(p.kind.as_str(), "sqlserver" | "oracle") {
        return Err("不支持该数据库".into());
    }
    if p.kind == "oracle" && p.database.trim().is_empty() {
        return Err("请填写 Oracle 服务名".into());
    }
    let mut child = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", QUERY])
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let query = serde_json::json!({"host":p.host,"port":p.port,"kind":p.kind,"username":p.username,"password":p.password,"database":p.database,"sql":sql,"table":table,"names":names,"edits":edits});
    let sent = child
        .stdin
        .take()
        .ok_or("无法载入查询")?
        .write_all(query.to_string().as_bytes());
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        let mut error = String::from_utf8_lossy(&output.stderr).into_owned();
        if !p.password.is_empty() {
            error = error.replace(&p.password, "••••")
        }
        return Err(error);
    }
    sent.map_err(|e| e.to_string())?;
    let data: Data =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("无法读取查询结果，{e}"))?;
    if data.columns.is_empty() {
        Ok(QueryOutcome::Changed(format!(
            "执行成功 · 影响了 {} 行",
            data.changed.max(0)
        )))
    } else {
        Ok(QueryOutcome::Rows(data.columns, data.rows))
    }
}

pub(in crate::app) fn tables(p: &DbProfile) -> Result<Vec<(String, String)>, String> {
    let sql = if p.kind == "sqlserver" {
        "SELECT name,'' FROM sys.objects WHERE type IN ('U','V') AND schema_id=SCHEMA_ID() ORDER BY name"
    } else {
        "SELECT table_name,comments FROM user_tab_comments WHERE table_type IN ('TABLE','VIEW') ORDER BY table_name"
    };
    let QueryOutcome::Rows(_, rows) = run(p, sql)? else {
        return Err("未返回表目录".into());
    };
    Ok(rows
        .into_iter()
        .filter_map(|r| Some((r.first()?.clone(), r.get(1).cloned().unwrap_or_default())))
        .collect())
}
