# RunPod Remote

RunPod Remote controls one running RunPod Tunnel Manager from one Android phone. The computer owns the RunPod API key, SSH agent, host trust and loopback forwards. The phone cannot reach model ports through the control API. It displays the latest desktop snapshot every three seconds while visible.

## Подключение и диагностика

- Оба устройства должны находиться в одной частной IPv4-подсети. Компьютер может быть подключён кабелем. Телефон должен использовать Wi-Fi. Гостевая сеть с изоляцией клиентов или VPN могут мешать соединению.
- Запустите программу на ПК, проверьте API-ключ, работающий профиль и службу OpenSSH Agent. В разделе **Настройки → Мобильное управление** выберите адрес домашнего адаптера. Разрешайте доступ только в доверенной сети. Для соединения используется TCP 18443. Открывать порт на роутере не требуется.
- Получите одноразовый QR-код на ПК. На телефоне разрешите доступ к камере и отсканируйте код. Секрет действует 120 секунд. Код после использования пропадает. Учётные данные привязки хранятся в диспетчере учётных данных Windows. Токен на Android шифруется ключом из Android Keystore.
- Для временной паузы выключите мобильное управление. Для смены телефона нажмите **Отозвать доступ** на ПК. Удаление данных на телефоне само по себе не отзывает доступ на ПК.
- Если адрес ПК изменился, телефон попробует найти его через mDNS. Если сеть блокирует обнаружение, отзовите доступ, выберите актуальный адаптер, забудьте компьютер в настройках телефона и повторите сопряжение. При смене подсети или адаптера нужно заново выбрать сеть на ПК.
- Отмена или одобрение SSH-ключа на одном устройстве закрывает запрос на другом. При ошибке связи проверьте состояние Pod перед повтором. Полные сообщения об ошибках хранятся в журнале на ПК.
- Обновление APK с другим тестовым ключом потребует удаления старого приложения и нового сопряжения. Не используйте предварительные сборки для публичного распространения.

## Настроить SSH

В RunPod Remote 1.1 выберите работающий Pod и профиль с сохранённым на ПК SSH-ключом. Нажмите **Настроить SSH…** под кнопкой подключения. Проверьте Pod и профиль, затем подтвердите. Для этой функции нужна версия Windows 0.6.0 или новее. Туннели должны быть отключены, TCP-порт 22 должен быть проброшен в RunPod.

Windows выполняет тот же сценарий, что и при локальной настройке. Он устанавливает или настраивает SSH-сервер в контейнере и добавляет публичный ключ профиля. Основной способ использует RunPod Exec и требует разрешения Terminal. Если Pod поддерживает Gateway, его можно выбрать вручную в диалоге. При отсутствии подтверждения проверьте журнал на ПК и состояние Pod перед повтором. После настройки подключите туннели отдельно.

## Build and verification

Use JDK 17, Android SDK Platform 35 and Build Tools 35.0.0. From this directory run the following command on Linux or use gradlew.bat on Windows.

```sh
./gradlew testDebugUnitTest lintDebug assemblePreview
```

The installable APK is app/build/outputs/apk/preview/app-preview.apk. The preview variant disables debugging and uses the build machine’s Android debug signing key. GitHub Actions uploads it as RunPodRemote.apk. Production distribution requires a stable release key.

The desktop builds from the root using the existing Windows workflow. Run cargo test and cargo clippy --all-targets -- -D warnings for local validation. The loopback HTTPS test runs without a RunPod account. The optional installer/RemotePreview.nsi script packages a cross-compiled preview separately from the Inno Setup installation. Run makensis -NOCD from a staging directory with LICENSE, assets/cube.ico, RunPodTunnelManager.exe, THIRD_PARTY_LICENSES.html and SBOM.cdx.json. Both desktop builds share account and profile settings.

## LAN protocol v1

The desktop advertises _rtm._tcp.local. only on the chosen adapter. An address found via mDNS is a hint. The phone checks the QR-provisioned SHA-256 public-key pin and the server’s installation-specific DNS name over TLS. The QR contains v, id, ip, pin and code. Pair once by sending code and name to POST /api/v1/pair. All other requests require the returned bearer token. Revoke in the desktop UI to invalidate the phone and rotate the server identity.

GET /api/v1/state returns the desktop view. POST requests require its current single-use revision. Paths relative to /api/v1 are refresh, pods/start, pods/stop, tunnels/connect, tunnels/disconnect, ssh/configure, ssh/approve and ssh/reject. For ssh/configure, check supportsSshSetup, use a running Pod with directPort, supply a profile index with hasSavedKey and choose method exec or gateway (only with hasGateway). The desktop reports sshSetup as running, done or unconfirmed. No command text or key material is accepted. Include pod for all commands except refresh, rate for start, the zero-based profile index for connect and fingerprint for SSH decisions. A 409 response requires a fresh snapshot and a new user decision. Never automatically retry a command. An accepted command returns a snapshot, with final results arriving through subsequent state reads.

For a real-device check, pair on a trusted LAN, verify both themes and the cube icon, compare the Pod list, switch profiles, minimize the desktop and reconnect Wi-Fi. Check revocation and rejection of an old QR. Only test paid actions with authorization. Verify that disconnecting leaves the Pod running.
