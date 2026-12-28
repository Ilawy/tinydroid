#!/bin/bash
# kamera.sh: the virtual camera with a photo, a looping video, and none (tests/cam). Camera2 preview,
# YUV_420_888 analysis and a JPEG photo go through the real framework classes.
cd "$(dirname "$0")/.."; BIN=${BIN:-target/${P:-quick}/tinydroid}; SYS=${SYS:-image}; O=${O:-target/kamera}; mkdir -p $O; A=target/cam.apk
[ -f $A ] && [ -z "$(find tests/cam tests/apk.sh -newer $A -type f)" ] || bash tests/apk.sh tests/cam $A > $O/apk.log 2>&1 || { cat $O/apk.log; exit 1; }
python3 - $O/photo.png <<'PY'
import struct, sys, zlib
w, h = 320, 240
rows = [b'\0' + b''.join(bytes([220, 30, 30]) if x < w // 2 else bytes([30, 200, 50]) for x in range(w)) for _ in range(h)]
def c(t, d): return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)
open(sys.argv[1], 'wb').write(b'\x89PNG\r\n\x1a\n' + c(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) + c(b'IDAT', zlib.compress(b''.join(rows))) + c(b'IEND', b''))
PY
bad=0
run() {
  local name=$1; shift; local D=target/kamera.$name.data L=$O/$name.log
  rm -rf $D; mkdir -p $D/data/system/grants
  [ "$name" = none ] || echo android.permission.CAMERA > $D/data/system/grants/id.tinydroid.cam
  timeout ${T:-40} $BIN $A --sys $SYS --data $D --no-adb --log 4 "$@" --script "wait 5000" > $L 2>&1 < /dev/null
  grep -aq "panicked" $L && { echo "$name: panic"; bad=1; }
}
run image --camera image:$O/photo.png
grep -aq "CamTest: cameras \[0\]" $O/image.log && grep -aq "CamTest: YUV 320x240 fmt 35 planes 3 rowStride 320 first \[91, 91" $O/image.log && grep -aq "CamTest: JPEG 320x240 bytes .* magic 65496" $O/image.log && grep -aq "CamTest: DONE yuv" $O/image.log && grep -aq "CamTest: DONE jpeg" $O/image.log && echo "image: preview, YUV and JPEG ok" || { echo "image: FAILED"; tail -20 $O/image.log; bad=1; }
run video --camera video:tests/suite/res/raw/mp4_gambar.mp4
grep -aq "CamTest: cameras \[0\]" $O/video.log && grep -aq "camera: virtual camera 80x48" $O/video.log && grep -aq "CamTest: DONE jpeg" $O/video.log && [ "$(grep -ac 'CamTest: YUV' $O/video.log)" -ge 5 ] && echo "video: frames loop ok" || { echo "video: FAILED"; tail -20 $O/video.log; bad=1; }
run none
grep -aq "CamTest: DONE denied" $O/none.log && ! grep -aq "camera: virtual" $O/none.log && echo "none: no camera, permission refused ok" || { echo "none: FAILED"; tail -20 $O/none.log; bad=1; }
exit $bad
