; Borda OLED NSIS Installer Styling & Hooks
!define MUI_BGCOLOR "000000"
!define MUI_TEXTCOLOR "F4F4F5"
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP_STRETCH "AspectFitHeight"
!define MUI_HEADERIMAGE_UNBITMAP_STRETCH "AspectFitHeight"
!define MUI_WELCOMEFINISHPAGE_BITMAP_STRETCH "AspectFitHeight"
!define MUI_INSTFILESPAGE_COLORS "F4F4F5 0A0A0D"
!define MUI_UNICON "${TAURIDIR}\icons\icon.ico"

; Clean, editorial Portuguese Welcome & Finish copy
!define MUI_WELCOMEPAGE_TITLE "Borda"
!define MUI_WELCOMEPAGE_TEXT "Substituto OLED nativo para a barra de tarefas do Windows.$\r$\n$\r$\nInstalado no seu perfil de usuário, sem exigir permissões de administrador.$\r$\n$\r$\nClique em Avançar para continuar."
!define MUI_FINISHPAGE_TITLE "Borda instalado"
!define MUI_FINISHPAGE_TEXT "Tudo pronto.$\r$\n$\r$\nAo abrir o Borda, a barra nativa do Windows será substituída automaticamente e restaurada sempre que você sair."

; Windows 11 Dark Title Bar on Installer & Uninstaller
!define MUI_CUSTOMFUNCTION_GUIINIT BordaGuiInit
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.BordaGuiInit

Function BordaGuiInit
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 1, i 4)'
FunctionEnd

Function un.BordaGuiInit
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 1, i 4)'
FunctionEnd

; Ensure Finish page checkboxes render crisp white text on pure OLED black
Function BordaFinishShow
  FindWindow $0 "#32770" "" $HWNDPARENT
  StrCpy $1 0
  borda_chk_loop:
    FindWindow $1 "Button" "" $0 $1
    IntCmp $1 0 borda_chk_done
    System::Call 'uxtheme::SetWindowTheme(p $1, w "", w "")'
    SetCtlColors $1 "F4F4F5" "000000"
    Goto borda_chk_loop
  borda_chk_done:
FunctionEnd

!macro NSIS_HOOK_PREFINISHPAGE
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW BordaFinishShow
!macroend
