#include "os_links.h"

namespace {

constexpr const wchar_t kInstanceMutex[] = L"Local\\md.cortex.app";
constexpr const wchar_t kWindowClassName[] = L"FLUTTER_RUNNER_WIN32_WINDOW";
constexpr const wchar_t kWindowTitle[] = L"CortexMD";
constexpr const char kLinkScheme[] = "cortexmd://";
constexpr const wchar_t kSchemeKey[] = L"Software\\Classes\\cortexmd";
// Links are short; anything longer is not one.
constexpr size_t kMostLinkBytes = 4096;

bool IsLink(const std::string& text) {
  return text.rfind(kLinkScheme, 0) == 0 && text.size() <= kMostLinkBytes;
}

// The running app's window; it may still be starting, so this waits up to 5 s.
HWND RunningWindow() {
  for (int tries = 0; tries < 50; tries++) {
    HWND window = ::FindWindowW(kWindowClassName, kWindowTitle);
    if (window != nullptr) {
      return window;
    }
    ::Sleep(100);
  }
  return nullptr;
}

bool SetString(HKEY key, const wchar_t* name, const std::wstring& value) {
  const DWORD bytes =
      static_cast<DWORD>((value.size() + 1) * sizeof(wchar_t));
  return ::RegSetValueExW(key, name, 0, REG_SZ,
                          reinterpret_cast<const BYTE*>(value.c_str()),
                          bytes) == ERROR_SUCCESS;
}

bool SetKey(const std::wstring& path, const wchar_t* name,
            const std::wstring& value) {
  HKEY key = nullptr;
  if (::RegCreateKeyExW(HKEY_CURRENT_USER, path.c_str(), 0, nullptr, 0,
                        KEY_SET_VALUE, nullptr, &key,
                        nullptr) != ERROR_SUCCESS) {
    return false;
  }
  const bool set = SetString(key, name, value);
  ::RegCloseKey(key);
  return set;
}

}  // namespace

bool HandToRunningApp(const std::vector<std::string>& arguments) {
  // Held until this app quits; the OS frees it then.
  ::CreateMutexW(nullptr, FALSE, kInstanceMutex);
  if (::GetLastError() != ERROR_ALREADY_EXISTS) {
    return false;
  }
  HWND window = RunningWindow();
  if (window == nullptr) {
    // Another launch is still starting or gone; this one quits all the same.
    return true;
  }
  for (const std::string& argument : arguments) {
    if (IsLink(argument)) {
      COPYDATASTRUCT data = {};
      data.dwData = kLinkCopyData;
      data.cbData = static_cast<DWORD>(argument.size());
      data.lpData = const_cast<char*>(argument.data());
      ::SendMessageW(window, WM_COPYDATA, 0, reinterpret_cast<LPARAM>(&data));
      break;
    }
  }
  if (::IsIconic(window)) {
    ::ShowWindow(window, SW_RESTORE);
  }
  ::SetForegroundWindow(window);
  return true;
}

void RegisterLinkScheme() {
  wchar_t path[MAX_PATH];
  const DWORD length = ::GetModuleFileNameW(nullptr, path, MAX_PATH);
  if (length == 0 || length == MAX_PATH) {
    return;
  }
  const std::wstring exe(path, length);
  const std::wstring key(kSchemeKey);
  SetKey(key, nullptr, L"URL:CortexMD link");
  SetKey(key, L"URL Protocol", L"");
  SetKey(key + L"\\DefaultIcon", nullptr, L"\"" + exe + L"\",0");
  SetKey(key + L"\\shell\\open\\command", nullptr,
         L"\"" + exe + L"\" \"%1\"");
}

std::string LinkFromCopyData(const COPYDATASTRUCT* data) {
  if (data == nullptr || data->dwData != kLinkCopyData ||
      data->lpData == nullptr || data->cbData > kMostLinkBytes) {
    return std::string();
  }
  std::string link(static_cast<const char*>(data->lpData), data->cbData);
  return IsLink(link) ? link : std::string();
}
