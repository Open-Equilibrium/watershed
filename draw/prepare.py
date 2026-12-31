from pathlib import Path
import sys,shutil,re
root=Path('liquid/app')
temp=Path('draw/shell')
os=sys.argv[1]
if os!='linux':shutil.copytree(temp/os,root/os)
else:
    p=root/'linux/CMakeLists.txt'
    text=p.read_text()
    text=text[:text.index('add_custom_target(liq')]+text[text.index('set(CMAKE_BUILD_WITH_INSTALL_RPATH'):]
    p.write_text(text[:text.index('install(PROGRAMS')]+text[text.index('install(FILES "../assets/web.json"'):])
pub=root/'pubspec.yaml'
s=pub.read_text()
s=re.sub(r'^  (libghostty|flterm|webview_flutter\w*):.*$','',s,flags=re.M)
s=re.sub(r'^hooks:.*?^flutter:', 'flutter:', s,flags=re.S|re.M)
s=s.replace('  ffi:', '  code_assets: 2.2.0\n  hooks: 2.2.0\n  ffi:')
s=re.sub(r'^    - assets/office/.*$','',s,flags=re.M)
pub.write_text(s.replace('  assets:\n','  assets:\n    - drawdata/\n'))
(root/'drawdata').mkdir(exist_ok=True)
shutil.copy('draw/layout.dart',root/'hook/build.dart')
lab=Path('liquid/liquid-core/examples/app_lab.rs')
s=lab.read_text().replace('let confinement = Confinement::Seatbelt;', 'let confinement = Confinement::'+('UnconfinedForTests' if os=='windows' else 'Linux')+';')
s=s.replace('let mut files = Files::default();','''if !matches!(folder.to_str(), Some("quiet" | "marked" | "blink" | "motion" | "big" | "compact" | "controls" | "t1000" | "t10000" | "t20000" | "t50000" | "t100000" | "t200000")) { return Err("unknown fixture".into()); }
        let folder = &std::env::current_exe()?.parent().ok_or("lab")?.join("fixtures").join(folder);
        let mut files = Files::default();''')
if (Path('draw/public')).is_dir():
    assert os in ('linux','android')
    s=s.replace('if !matches!(folder.to_str()', """let public = matches!(folder.as_os_str().as_encoded_bytes(), [b'a'..=b'd', b'0'..=b'9', b'0'..=b'9', b'0'..=b'9']);
        if !public && !matches!(folder.to_str()""")
lab.write_text(s)

if os=='android':
    p=root/'tool/app_lab_workspace.dart'
    s=p.read_text().replace('_server.stdin.writeln','_server.writeln').replace('final Process _server','final Socket _server').replace('_server.stdout.transform','_server.cast<List<int>>().transform')
    s=s[:s.index('    final program')] + '''    final server=await Socket.connect(InternetAddress.loopbackIPv4,43453);
        server.writeln('${page ? 'B' : 'A'}:$folder');
    ''' + s[s.index('    return ._(server);'):]
    p.write_text(s.replace('_server.kill()', '_server.destroy()').replace('_server.pid','0'))

    kt=next((root/'android/app/src/main/kotlin').rglob('MainActivity.kt'))
    shutil.copy('draw/MainActivity.kt',kt)
    gradle=root/'android/app/build.gradle.kts'
    gradle.write_text(gradle.read_text()+'''
dependencies {
    implementation(files("webkit.aar"))
}
''')
