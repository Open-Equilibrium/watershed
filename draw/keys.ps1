$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
if ($args[0] -eq 'type') {
  [System.Windows.Forms.SendKeys]::SendWait($args[3])
} else {
  foreach ($value in $args[1..($args.Count-1)]) {
    $text = switch ($value) {
      'Tab' { '{TAB}' }
      'Right' { '{RIGHT}' }
      default { $value -replace 'ctrl\+', '^' }
    }
    [System.Windows.Forms.SendKeys]::SendWait($text)
    Start-Sleep -Milliseconds 80
  }
}
