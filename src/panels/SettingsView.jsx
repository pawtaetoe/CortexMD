import { useState } from 'react'
import { FONT_SIZES, FONT_STYLES } from '../pages/noteFont.js'
import { NOTE_WIDTHS } from '../pages/noteWidth.js'
import { GitHubSettings } from '../github/GitHubSettings.jsx'
import { PeersSettings } from '../peers/PeersSettings.jsx'
import { AccountSettings } from '../server/AccountSettings.jsx'
import { AgentAccessSettings } from './AgentAccessSettings.jsx'
import { ServerSettings } from './ServerSettings.jsx'
import { SettingsSection } from './SettingsSection.jsx'
import { smallButton } from './settingsControls.js'
import { isMobile } from '../ui/compact.js'
import { SegmentedControl } from '../ui/SegmentedControl.jsx'

// The app's preferences, in their own tab; changes apply at once.
// - `width`, `onWidth(id)`: the notes' width (noteWidth.js).
// - `font`, `onFont(kind, id)`: every note's default `{ style, size }` (noteFont.js); a
//   page's ⋯ menu can set its own.
// - `onServerChange(info)`: Server was turned on or off or paired (vault.js `serverInfo`).
// - `serverVersion`: goes up when the server changed elsewhere (a join link), reading the
//   server's sections again.
// - `onManageRepos()`: opens the Repository admin tab.
// - `onImportNotion()`, `importing`: starts Import from Notion (desktop only), and whether
//   one is running.
// Server, the account sections, Peers, GitHub and Agent access load and change their own
// settings; the account sections show while the server is on and this device paired.
export function SettingsView({
  width,
  onWidth,
  font,
  onFont,
  onServerChange,
  serverVersion = 0,
  onManageRepos,
  onImportNotion,
  importing,
}) {
  // The server settings Server shows (vault.js `serverInfo`), null until read.
  const [server, setServer] = useState(null)
  // Goes up when this device signed itself out, reading Server again.
  const [signedOut, setSignedOut] = useState(0)
  const paired = Boolean(server?.enabled && server?.deviceId)
  const serverKey = `${server?.url}:${paired && server.deviceId}`
  const choices = [
    {
      label: 'Note width',
      options: NOTE_WIDTHS.map(({ id, label, short }) => ({ id, label: `${label} width`, short })),
      value: width,
      onChange: onWidth,
    },
    {
      label: 'Font',
      options: FONT_STYLES,
      value: font.style,
      onChange: (id) => onFont('style', id),
    },
    {
      label: 'Text size',
      options: FONT_SIZES,
      value: font.size,
      onChange: (id) => onFont('size', id),
    },
  ]
  return (
    <div className="mx-auto w-full max-w-4xl px-6 pt-10 pb-24 md:px-12">
      <h1 className="text-2xl font-semibold text-stone-900 dark:text-stone-100">Settings</h1>
      <div className="mt-10 space-y-14">
        <SettingsSection
          id="appearance-heading"
          title="Appearance"
          description="How every note reads. A page’s ⋯ menu can set its own font and text size."
        >
          {choices.map(({ label, options, value, onChange }) => (
            <div key={label} className="space-y-1.5">
              <p aria-hidden="true" className="text-sm text-stone-600 dark:text-stone-300">
                {label}
              </p>
              <SegmentedControl
                label={label}
                options={options.map(({ id, label: name, short }) => ({ id, label: name, short }))}
                value={value}
                onChange={onChange}
              />
            </div>
          ))}
        </SettingsSection>
        <ServerSettings
          key={`${serverVersion}:${signedOut}`}
          onChange={onServerChange}
          onInfo={setServer}
        />
        {paired && (
          <AccountSettings
            key={`${serverKey}:${serverVersion}`}
            onSignedOut={(info) => {
              onServerChange(info)
              setSignedOut((count) => count + 1)
            }}
          />
        )}
        {server && <PeersSettings version={`${serverKey}:${serverVersion}`} />}
        <GitHubSettings onManage={onManageRepos} />
        {/* Coding agents don't run on phones, so there is no endpoint (docs/02 §6). */}
        {!isMobile && <AgentAccessSettings />}
        {!isMobile && (
          <SettingsSection
            id="notion-heading"
            title="Import from Notion"
            description="Brings in a Notion “Markdown & CSV” export zip under one new page, with a report of anything left behind."
          >
            <button
              type="button"
              disabled={importing}
              onClick={onImportNotion}
              className={smallButton}
            >
              {importing ? 'Importing…' : 'Choose export zip…'}
            </button>
          </SettingsSection>
        )}
      </div>
    </div>
  )
}
