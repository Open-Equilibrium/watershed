import 'dart:io';
import 'dart:ui' as ui;
import 'package:flutter/widgets.dart';

void main() async {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const SizedBox());
  await WidgetsBinding.instance.endOfFrame;
  final rec=ui.PictureRecorder();
  final canvas=Canvas(rec);
  const clip=Rect.fromLTWH(50,30,200,60);
  canvas..drawColor(const Color(0xff0000ff),BlendMode.src)..drawRect(const Rect.fromLTWH(0,0,320,120),Paint()..color=const Color(0xffff0000));
  canvas.drawRect(const Rect.fromLTWH(0,65,320,55),Paint()..color=const Color(0xff00ff00));
  final pic=rec.endRecording();
  for(final name in [Platform.environment['FILTER']!]){
    final blur=ui.ImageFilter.blur(sigmaX:8,sigmaY:8,tileMode:TileMode.decal);
    ui.ImageFilter filter=blur;
    if(name!='basic'){
      final frag=(await ui.FragmentProgram.fromAsset('$name.frag')).fragmentShader();
      final data=[clip.left,clip.top,clip.right,clip.bottom,1.0,0.0,0.0,1.0,0.0,0.0,32.0];
      for(final (index,v) in data.indexed) {frag.setFloat(index+2,v);}
      filter=ui.ImageFilter.compose(outer:blur,inner:ui.ImageFilter.shader(frag));
    }
    final scene=(ui.SceneBuilder()..addPicture(Offset.zero,pic)..pushClipRect(clip)..pushBackdropFilter(filter)..pop()..pop()).build();
    final frame=await scene.toImage(320,400);
    final bytes=(await frame.toByteData())!;
    String pixel(int x,int y)=>bytes.getUint32(4*(320*y+x)).toRadixString(16);
    print('probe filter=$name top=${pixel(110,40)} middle=${pixel(110,60)} bottom=${pixel(110,85)} outside=${pixel(110,300)}');
    frame.dispose();
    scene.dispose();
  }
  pic.dispose();
  exit(0);
}
