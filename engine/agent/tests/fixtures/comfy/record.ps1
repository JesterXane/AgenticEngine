# Records real replies from the local ComfyUI for the runner's test fixtures. Runs in the
# foreground: starts the server if it isn't up, makes a few requests, and stops the server again
# if (and only if) this script started it.
#
# -Root is ComfyUI's portable folder (the one holding python_embeded and ComfyUI); -Out is where
# the replies are written.
param([Parameter(Mandatory)][string]$Out, [Parameter(Mandatory)][string]$Root)
$ErrorActionPreference = 'Stop'
$root = $Root
New-Item -ItemType Directory -Force $Out | Out-Null

function Raw([string]$method, [string]$path, [string]$body) {
    $req = [System.Net.HttpWebRequest]::Create("http://127.0.0.1:8188$path")
    $req.Method = $method
    $req.Timeout = 30000
    if ($body) {
        $bytes = [Text.Encoding]::UTF8.GetBytes($body)
        $req.ContentType = 'application/json'
        $req.ContentLength = $bytes.Length
        $s = $req.GetRequestStream(); $s.Write($bytes, 0, $bytes.Length); $s.Close()
    }
    try { $resp = $req.GetResponse() }
    catch [System.Net.WebException] { $resp = $_.Exception.Response; if (-not $resp) { throw } }
    $ms = New-Object IO.MemoryStream
    $resp.GetResponseStream().CopyTo($ms)
    $result = @{ status = [int]$resp.StatusCode; type = $resp.ContentType; bytes = $ms.ToArray(); headers = $resp.Headers.ToString() }
    $resp.Close()
    return $result
}

function Save([string]$name, $reply) {
    [IO.File]::WriteAllBytes((Join-Path $Out $name), $reply.bytes)
    "{0}: HTTP {1}, {2}, {3} bytes" -f $name, $reply.status, $reply.type, $reply.bytes.Length
}

function Up {
    $c = New-Object Net.Sockets.TcpClient
    try { $c.Connect('127.0.0.1', 8188); return $true } catch { return $false } finally { $c.Close() }
}

$started = $null
if (Up) { "server: already running; it will be left running" }
else {
    $started = Start-Process -FilePath "$root\python_embeded\python.exe" `
        -ArgumentList '-s', 'ComfyUI\main.py', '--windows-standalone-build', '--disable-auto-launch' `
        -WorkingDirectory $root -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput (Join-Path $Out 'server.out.txt') -RedirectStandardError (Join-Path $Out 'server.err.txt')
    $deadline = (Get-Date).AddSeconds(240)
    while (-not (Up)) {
        if ($started.HasExited) { throw "the server exited with code $($started.ExitCode)" }
        if ((Get-Date) -gt $deadline) { throw 'the server did not start listening within 240 s' }
        Start-Sleep -Milliseconds 500
    }
    "server: started, pid $($started.Id)"
}

try {
    Save 'system_stats.json' (Raw 'GET' '/system_stats' $null)
    Save 'object_info.EmptyImage.json' (Raw 'GET' '/object_info/EmptyImage' $null)
    Save 'object_info.SaveImage.json' (Raw 'GET' '/object_info/SaveImage' $null)

    # A model-free job: a blank image into a save node.
    $workflow = '{"1":{"class_type":"EmptyImage","inputs":{"width":64,"height":64,"batch_size":1,"color":0}},"2":{"class_type":"SaveImage","inputs":{"images":["1",0],"filename_prefix":"agentic_fixture"}}}'
    [IO.File]::WriteAllText((Join-Path $Out 'workflow.blank.api.json'), $workflow, (New-Object Text.UTF8Encoding($false)))
    $queued = Raw 'POST' '/prompt' ('{"prompt":' + $workflow + '}')
    Save 'prompt.ok.json' $queued
    $id = ([Text.Encoding]::UTF8.GetString($queued.bytes) | ConvertFrom-Json).prompt_id
    "prompt_id: $id"
    if ($id) {
        $first = Raw 'GET' "/history/$id" $null
        Save 'history.first-poll.json' $first
        $polls = 1
        $deadline = (Get-Date).AddSeconds(120)
        do {
            Start-Sleep -Milliseconds 250
            $h = Raw 'GET' "/history/$id" $null
            $polls++
            $text = [Text.Encoding]::UTF8.GetString($h.bytes)
        } while ($text.Trim() -eq '{}' -and (Get-Date) -lt $deadline)
        "polls until an entry appeared: $polls"
        Save 'history.done.json' $h
        $entry = ($text | ConvertFrom-Json).$id
        foreach ($node in $entry.outputs.PSObject.Properties) {
            foreach ($image in $node.Value.images) {
                $q = "/view?filename=$([uri]::EscapeDataString($image.filename))&subfolder=$([uri]::EscapeDataString($image.subfolder))&type=$([uri]::EscapeDataString($image.type))"
                "view: $q"
                Save 'view.png' (Raw 'GET' $q $null)
                $file = Join-Path (Join-Path "$root\ComfyUI\output" $image.subfolder) $image.filename
                if (Test-Path $file) { Remove-Item $file -Confirm:$false; "removed the test output $($image.filename) from ComfyUI's output folder" }
            }
        }
    }
    Save 'history.unknown-id.json' (Raw 'GET' '/history/00000000-0000-0000-0000-000000000000' $null)

    # Replies to bad jobs.
    Save 'prompt.unknown-class.json' (Raw 'POST' '/prompt' '{"prompt":{"1":{"class_type":"NoSuchNodeClass","inputs":{}}}}')
    Save 'prompt.missing-input.json' (Raw 'POST' '/prompt' '{"prompt":{"1":{"class_type":"EmptyImage","inputs":{"width":64,"height":64,"batch_size":1,"color":0}},"2":{"class_type":"SaveImage","inputs":{"filename_prefix":"agentic_fixture"}}}}')
    Save 'prompt.bad-value.json' (Raw 'POST' '/prompt' '{"prompt":{"1":{"class_type":"EmptyImage","inputs":{"width":"wide","height":64,"batch_size":1,"color":0}},"2":{"class_type":"SaveImage","inputs":{"images":["1",0],"filename_prefix":"agentic_fixture"}}}}')
    Save 'prompt.no-prompt.json' (Raw 'POST' '/prompt' '{}')
    Save 'prompt.not-json.json' (Raw 'POST' '/prompt' 'not json')
    Save 'view.missing.txt' (Raw 'GET' '/view?filename=no-such-file.png&subfolder=&type=output' $null)
}
finally {
    if ($started) {
        Stop-Process -Id $started.Id -Force -Confirm:$false
        "server: stopped (this script started it)"
    }
}
