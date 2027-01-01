static void desktop(Web& web, const std::string& test) {
  auto primary = gtk_clipboard_get(GDK_SELECTION_PRIMARY);
  auto page = test == "primary" ? sealed(web, true, true, "LiquidRenderSize") : sealed(web);
  gtk_widget_set_size_request(GTK_WIDGET(page), 640, 350);
  gtk_widget_show(GTK_WIDGET(page));
  pause_ms(300);
  if (test == "mounts") {
    load(page, "<body style=height:3000px>");
    g_assert(system("xdotool mousemove 60 60 click --repeat 3 --delay 50 5") == 0);
    WAIT(!gtk_widget_has_focus(GTK_WIDGET(page)) && script(page, "scrollY>0") == "true");
    load(page, "<p>Example</p>");
    g_autofree char* home = g_shell_quote(g_get_home_dir());
    g_autofree char* cache = g_shell_quote(g_get_user_cache_dir());
    auto probe = std::string(g_getenv("GITHUB_ACTIONS") ? "sudo " : "") + "python3 test/mounts.py " +
                 std::to_string(getpid()) + " " + home + " " + cache;
    g_assert(system(probe.c_str()) == 0);
    return;
  }
  g_assert(system("xdotool mousemove 800 550 click 1") == 0);
  pause_ms(200);
  if (test == "media") {
    auto movie = read_file(std::string(g_get_home_dir()) + "/movie");
    load(page, "<video id=v></video><script>const data=atob('" + movie + R"JS(');
      const report=s=>LiquidPreview.postMessage(s);
      onerror=e=>report(String(e));
      v.src=URL.createObjectURL(new Blob([Uint8Array.from(data,c=>c.charCodeAt(0))],{type:'video/webm'}));
      let picture=false;
      onclick=()=>v.play().catch(e=>report(String(e)));
      v.ontimeupdate=()=>{
        if(v.readyState<2 || picture) return;
        const canvas=document.createElement('canvas').getContext('2d');
        canvas.drawImage(v,0,0);
        const [r,g,b]=canvas.getImageData(10,10,1,1).data;
        picture=r>200 && g<50 && b<50;
      };
      v.onended=()=>report([v.currentTime>1,picture].join(','))
      </script>)JS");
    pause_ms(300);
    g_assert(system("xdotool mousemove 60 60 click 1") == 0);
    WAIT(saw("said true,true"));
    g_assert(g_file_test(g_getenv("GST_REGISTRY"), G_FILE_TEST_IS_REGULAR));
    return;
  }
  gtk_clipboard_set_text(primary, "Original", -1);
  auto expect = [&](const char* wanted) {
    pause_ms(300);
    g_autofree char* text = gtk_clipboard_wait_for_text(primary);
    g_assert_cmpstr(text, ==, wanted);
    g_print("Primary: %s\n", wanted);
  };
  expect("Original");
  load(page,
       "<body><span>Example</span><script>getSelection().selectAllChildren(document.querySelector('span'))</"
       "script>");
  g_assert(script(page, "getSelection().toString()") == "Example");
  expect("Original");
  script(page, "getSelection().removeAllRanges();0");
  g_assert(system("xdotool mousemove 60 60 click 1") == 0);
  WAIT(gtk_widget_has_focus(GTK_WIDGET(page)));
  g_assert(system("xdotool key ctrl+a") == 0);
  expect("Example");
  script(page, "document.body.innerText='Later';getSelection().selectAllChildren(document.body);0");
  expect("Example");
  script(page, "getSelection().removeAllRanges();0");
  g_assert(system("xdotool mousemove 22 17 click --repeat 2 --delay 80 1") == 0);
  expect("Later");
  auto entry = gtk_entry_new();
  gtk_layout_put(web.layout, entry, 0, 400);
  gtk_widget_set_size_request(entry, 350, 60);
  gtk_widget_show(entry);
  pause_ms(200);
  g_assert(system("xdotool mousemove 60 430 click 2") == 0);
  WAIT(!strcmp(gtk_entry_get_text(GTK_ENTRY(entry)), "Later"));
  g_assert(system("printf Newer | wl-copy --primary") == 0);
  expect("Newer");
  g_assert(script(page, "String(getSelection())") == "Later");
  g_assert(system("xdotool mousemove 22 17 click 1") == 0);
  expect("Newer");
  g_assert(script(page, "getSelection().isCollapsed") == "true");
  web.close(-1);
  auto embed = open(web, 2, store, "example");
  g_assert(script(embed, "getSelection().selectAllChildren(document.body);String(getSelection())") == "here");
  expect("Newer");
}
