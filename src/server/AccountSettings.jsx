import { Loaded, useAdminData } from '../github/admin/AdminSection.jsx'
import { SettingsSection } from '../panels/SettingsSection.jsx'
import { badge } from '../ui/badge.js'
import { me } from './account.js'
import { AgentTokenSettings } from './AgentTokenSettings.jsx'
import { DevicesSettings } from './DevicesSettings.jsx'
import { PeopleSettings } from './PeopleSettings.jsx'

// The Settings sections for the user's account on the server (docs/03 §4), shown while it is
// on and this device paired: Account, Devices, Agent tokens, and People for the admin.
// - `onSignedOut(info)`: this device revoked itself, with vault.js `serverInfo` after.
export function AccountSettings({ onSignedOut }) {
  const data = useAdminData('me', me)
  const account = data.ready?.data
  return (
    <>
      <SettingsSection
        id="account-heading"
        title="Account"
        description="Who this device is signed in as on the server."
      >
        <Loaded ready={data.ready} retry={data.retry} what="your account" rows={1}>
          {(who) => (
            <div className="space-y-0.5 text-sm">
              <p className="flex flex-wrap items-center gap-2">
                <span className="font-medium">{who.name}</span>
                {who.admin && <span className={badge}>Admin</span>}
                {who.guest && <span className={badge}>Guest</span>}
              </p>
              <p className="break-all text-stone-500 dark:text-stone-400">{who.email}</p>
            </div>
          )}
        </Loaded>
      </SettingsSection>
      <DevicesSettings onSignedOut={onSignedOut} />
      <AgentTokenSettings />
      {account?.admin && <PeopleSettings self={account.user} canEmail={account.canEmail} />}
    </>
  )
}
