# Windows PowerShell 5.1。每次只处理一句，输入输出为 UTF-8 JSON 行。
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$utf8 = [Text.UTF8Encoding]::new($false)
# Console.In 的同步包装会阻塞 ReadLineAsync，必须直接读取管道。
$reader = [IO.StreamReader]::new([Console]::OpenStandardInput(), $utf8)
$writer = [IO.StreamWriter]::new([Console]::OpenStandardOutput(), $utf8)
$writer.AutoFlush = $true

function Send-SpeechEvent($message) {
    $writer.WriteLine((ConvertTo-Json -InputObject $message -Compress))
}

function Send-SpeechError([string]$message) {
    Send-SpeechEvent @{ type = 'error'; text = $message }
}

$speaker = $null
$recognizer = $null
$failure = '无法读取语音请求，请重新开始。'
try {
    $request = ConvertFrom-Json -InputObject $reader.ReadLine()
    $command = $reader.ReadLineAsync()
    $failure = 'Windows 语音组件不可用，请检查系统语音设置。'
    Add-Type -AssemblyName System.Speech
    if ($command.IsCompleted -and $command.Result -ne 'finish') { return }

    if ($request.action -eq 'speak') {
        if ([string]::IsNullOrWhiteSpace($request.text)) {
            Send-SpeechError '没有可以朗读的文字。'
            return
        }
        $failure = '无法启动中文朗读，请检查 Windows 语音包和默认播放设备。'
        $speaker = [System.Speech.Synthesis.SpeechSynthesizer]::new()
        $voice = $speaker.GetInstalledVoices() |
            Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.Name -eq 'zh-CN' } |
            Select-Object -First 1
        if (!$voice) {
            Send-SpeechError '未找到中文朗读声音，请在 Windows 语音设置中添加简体中文语音包。'
            return
        }
        $speaker.SelectVoice($voice.VoiceInfo.Name)
        $speaker.SetOutputToDefaultAudioDevice()
        Register-ObjectEvent $speaker SpeakCompleted -SourceIdentifier spoken
        if ($command.IsCompleted) { return }
        # 只传纯文本，不将回复解释为 SSML。
        $null = $speaker.SpeakAsync([string]$request.text)
        while (!$command.IsCompleted) {
            foreach ($done in Get-Event) {
                if ($done.SourceIdentifier -ne 'spoken' -or $command.IsCompleted) { continue }
                if ($done.SourceEventArgs.Error) {
                    Send-SpeechError '朗读中断，请检查默认播放设备。'
                } elseif (!$done.SourceEventArgs.Cancelled) {
                    Send-SpeechEvent @{ type = 'spoken' }
                }
                return
            }
            [Threading.Thread]::Sleep(30)
        }
        return
    }
    if ($request.action -ne 'listen') {
        Send-SpeechError '无法识别语音请求。'
        return
    }

    $failure = '无法启动中文听写，请检查 Windows 简体中文语音识别组件。'
    $engine = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers() |
        Where-Object { $_.Culture.Name -eq 'zh-CN' } | Select-Object -First 1
    if (!$engine) {
        Send-SpeechError '未找到中文听写引擎，请在 Windows 语言选项中安装简体中文语音识别。'
        return
    }
    $recognizer = [System.Speech.Recognition.SpeechRecognitionEngine]::new($engine)
    $recognizer.LoadGrammar([System.Speech.Recognition.DictationGrammar]::new())
    $pause = [TimeSpan]::FromMilliseconds(1200)
    $recognizer.EndSilenceTimeout = $pause
    $recognizer.EndSilenceTimeoutAmbiguous = $pause
    foreach ($name in 'AudioLevelUpdated','SpeechDetected','SpeechHypothesized','SpeechRecognized','SpeechRecognitionRejected','RecognizeCompleted') {
        Register-ObjectEvent $recognizer $name -SourceIdentifier $name
    }
    if ($command.IsCompleted -and $command.Result -ne 'finish') { return }
    $failure = '无法打开麦克风，请检查默认录音设备和 Windows 麦克风权限。'
    $recognizer.SetInputToDefaultAudioDevice()
    $recognizer.RecognizeAsync([System.Speech.Recognition.RecognizeMode]::Multiple)
    Send-SpeechEvent @{ type = 'ready' }
    $failure = '听写中断，请检查麦克风后重试。'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $started = $null
    $pauseAt = $null
    $stopping = $null
    $text = ''
    $hypothesis = ''
    $pendingSpeech = $false
    $peakLevel = 0
    $nextLevel = 0
    while ($true) {
        $now = $clock.ElapsedMilliseconds
        if ($command.IsCompleted) {
            if ($command.Result -ne 'finish') { return }
            $command = $reader.ReadLineAsync()
            if ($null -eq $stopping) {
                $stopping = $now
                $recognizer.RecognizeAsyncStop()
            }
        }
        if ($null -ne $started -and $now - $started -ge 60000) {
            Send-SpeechError '单次语音超过 60 秒，本次未发送。请分段说。'
            return
        }
        foreach ($event in Get-Event) {
            Remove-Event -EventIdentifier $event.EventIdentifier
            $data = $event.SourceEventArgs
            switch ($event.SourceIdentifier) {
                'AudioLevelUpdated' {
                    if ($data.AudioLevel -gt $peakLevel) { $peakLevel = $data.AudioLevel }
                }
                'SpeechDetected' {
                    if ($null -eq $started) { $started = $now }
                    $pendingSpeech = $true
                    $pauseAt = $null
                }
                'SpeechHypothesized' {
                    if ($null -eq $started) { $started = $now }
                    $pendingSpeech = $true
                    $pauseAt = $null
                    $hypothesis = $data.Result.Text
                    $nextLevel = 0
                }
                'SpeechRecognized' {
                    if ($null -eq $started) { $started = $now }
                    $text += $data.Result.Text
                    $hypothesis = ''
                    $pendingSpeech = $false
                    $nextLevel = 0
                    # 引擎可能先分句。计算已识别音频后的静音，避免重复等待或提前截断。
                    $audio = $data.Result.Audio
                    $silence = $recognizer.RecognizerAudioPosition - ($audio.AudioPosition + $audio.Duration)
                    $pauseAt = $now + [Math]::Max(0.0, ($pause - $silence).TotalMilliseconds)
                }
                'SpeechRecognitionRejected' {
                    Send-SpeechError '没听清，本次未发送。请靠近麦克风再说一次。'
                    return
                }
                'RecognizeCompleted' {
                    if ($command.IsCompleted -and $command.Result -ne 'finish') { return }
                    # RecognizeAsyncStop 也会标记 Cancelled，仅接受本进程主动收尾后的完整识别结果。
                    if ($data.Error -or ($data.Cancelled -and $null -eq $stopping)) {
                        Send-SpeechError $failure
                    } elseif (!$text.Trim() -or $pendingSpeech) {
                        Send-SpeechError '没听清，本次未发送。请再说一次。'
                    } else {
                        Send-SpeechEvent @{ type = 'final'; text = $text.Trim() }
                    }
                    return
                }
            }
        }
        if ($null -ne $stopping) {
            if ($now - $stopping -gt 4000) {
                Send-SpeechError '听写未能完成，本次未发送。请重试。'
                return
            }
        } elseif (!$hypothesis -and !$text -and $now -ge 12000) {
            Send-SpeechError '没有听到声音，请检查麦克风后再试。'
            return
        } elseif ($null -ne $pauseAt -and $now -ge $pauseAt -and $recognizer.AudioState -ne 'Speech') {
            $stopping = $now
            $recognizer.RecognizeAsyncStop()
        } elseif ($now -ge $nextLevel) {
            $level = [Math]::Max([int]$peakLevel, [int]$recognizer.AudioLevel) / 100.0
            $peakLevel = 0
            Send-SpeechEvent @{ type = 'partial'; text = $text + $hypothesis; level = $level }
            $nextLevel = $now + 80
        }
        [Threading.Thread]::Sleep(25)
    }
} catch {
    Send-SpeechError $failure
} finally {
    foreach ($subscription in Get-EventSubscriber) {
        Unregister-Event -SubscriptionId $subscription.SubscriptionId -ErrorAction SilentlyContinue
    }
    if ($recognizer) {
        $recognizer.RecognizeAsyncCancel()
        $recognizer.Dispose()
    }
    if ($speaker) {
        $speaker.SpeakAsyncCancelAll()
        $speaker.Dispose()
    }
}
