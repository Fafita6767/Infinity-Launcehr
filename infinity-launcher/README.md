# Infinity Launcher

## Carpetas
- src/App.tsx: pantallas Jugar, Instancias, Ajustes y Consola
- src/api.ts: único punto de contacto entre la interfaz y Rust
- src-tauri/src/instances.rs: instancias en disco
- src-tauri/src/java.rs: detección de Java
- src-tauri/src/download.rs: descarga con verificación SHA-1
- src-tauri/src/launch.rs: proceso de Java y registros

## Cuentas
- **Premium:** inicio de sesión oficial de Microsoft.
- **No Premium:** nombre propio (3 a 16 letras, números o _), sin token. Se rechazan los nombres de cuentas Premium consultando a Mojang (si no se puede comprobar, no se entra). Es un control del launcher: para protegerlos en un servidor, usa `online-mode=true` o un plugin de autenticación. El UUID es el mismo que asigna un servidor con `online-mode=false`. Solo da acceso a las instancias de este equipo; skins, instancias compartidas, noticias, tiempo de juego y administración requieren Premium. Sigue haciendo falta internet para preparar el juego.
- El perfil No Premium se guarda en `offline-profile.txt` (carpeta de datos de la app); la cuenta de Microsoft, en el Administrador de credenciales.

## Configurar
1. Azure: registra una app para "cuentas personales de Microsoft" y activa "Permitir flujos de cliente público".
2. Pide a Mojang acceso a la API de Minecraft: https://aka.ms/mce-reviewappid
3. PowerShell: `$env:IL_CLIENT_ID="tu-id"; $env:IL_SERVER="https://tu-servidor"` (sin IL_SERVER usa http://127.0.0.1:8787)
4. Servidor: `cd server`, `$env:ADMIN_UUID="tu-uuid-de-minecraft"; node server.mjs`. En internet, ponlo detrás de HTTPS.

## Crear el .exe sin instalar nada
1. Sube esta carpeta a un repositorio de GitHub (incluida `.github`).
2. En Settings > Secrets and variables > Actions > Variables crea `IL_CLIENT_ID` e `IL_SERVER`.
3. Pestaña Actions > "Crear instalador" > Run workflow. Al terminar, descarga `InfinityLauncher-exe`.

## Actualizaciones automáticas (opcional, repositorio público)
1. Genera la clave una sola vez: `npx @tauri-apps/cli signer generate -w infinity.key`
2. En GitHub: secretos `TAURI_SIGNING_PRIVATE_KEY` (contenido de infinity.key) y `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; variable `IL_UPDATE_PUBKEY` (contenido de infinity.key.pub).
3. Cada compilación publica un Release y los launchers instalados se actualizan al abrirse. No subas infinity.key.

## Probar
    npm install
    npm run dev                  # interfaz en el navegador (demo)
    # Iconos provisionales incluidos; cámbialos con: npm run tauri icon tu-logo.png
    npm run tauri dev
Requisitos en Windows: Node 20+, Rust (rustup), Visual Studio C++ Build Tools y WebView2.

## Instalador de Windows
`npm run tauri build` genera MSI (WiX) y EXE (NSIS) en src-tauri/target/release/bundle/.
Los accesos directos los crea el instalador, no la interfaz. Firma ambos con un certificado de código.

## Seguridad y legalidad
- [x] Premium: Microsoft (código de dispositivo), Xbox Live y comprobación de propiedad del juego
- [ ] El modo No Premium no comprueba la propiedad del juego: revisar las normas de uso de Minecraft (https://www.minecraft.net/usage-guidelines) y el EULA antes de distribuirlo
- [ ] Solicitar a Mojang el acceso de tu app de Azure a la API de Minecraft
- [x] Tokens en el Administrador de credenciales de Windows; nunca en localStorage ni en logs
- [x] Ids y rutas de descarga validados
- [x] SHA-1 comprobado antes de guardar
- [ ] Verificar de nuevo el classpath y validar su ruta
- [x] Java sin shell
- [ ] No redistribuir archivos de Mojang; descargar desde sus servidores
- [ ] Indicar que no es un producto oficial de Mojang ni Microsoft (normas de uso de Minecraft)

## Pendiente
Cargadores distintos de Fabric, crear más instancias jugables, descarga automática de Java 21 y recuento real de último uso.

## Supuestos
Windows x64, identificador studio.infinity.launcher, sin canal de actualización ni certificado de firma.
