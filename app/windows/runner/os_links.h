#ifndef RUNNER_OS_LINKS_H_
#define RUNNER_OS_LINKS_H_

#include <windows.h>

#include <string>
#include <vector>

// `cortexmd://` invite and sign-in links (docs/06 §3) on Windows: one app per
// user, a later launch handing its link to the running window.

// Marks the WM_COPYDATA a later launch sends with its link.
constexpr ULONG_PTR kLinkCopyData = 0x434D444C;  // "CMDL"

// True when another CortexMD runs: it got `arguments`' link, if any, and came
// to the front, so this launch should quit.
bool HandToRunningApp(const std::vector<std::string>& arguments);

// Points cortexmd:// at this executable for the user, as the installer does,
// so an unpacked zip or a moved install still opens links.
void RegisterLinkScheme();

// The link a WM_COPYDATA carries; empty when it is not one.
std::string LinkFromCopyData(const COPYDATASTRUCT* data);

#endif  // RUNNER_OS_LINKS_H_
