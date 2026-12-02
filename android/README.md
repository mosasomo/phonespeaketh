# PhoneSpeaketh for Android

Plays the sound of a computer running PhoneSpeaketh on your phone.

Install: copy `build/PhoneSpeaketh.apk` to the phone and open it (allow "install unknown apps" when asked),
or with the phone plugged in and USB debugging on: `adb install -r build/PhoneSpeaketh.apk`.

Use: phone and computer on the same Wi-Fi. Open the app, tap the computer under Servers
(or type its IP address, shown on the computer's Server page). It keeps playing with the screen off;
stop it with the power button or the notification's Disconnect.

Rebuild: `powershell -ExecutionPolicy Bypass -File build.ps1` (needs a JDK and the Android SDK; see the
top of build.ps1, including how to sign with a release key).
