import { useState } from 'react'
import { field, smallButton } from '../../panels/settingsControls.js'
import { archiveRepo, repoSettings, setTopics, updateRepo } from '../admin.js'
import {
  ActionNote,
  Loaded,
  caption,
  muted,
  useAdminAction,
  useAdminData,
} from './AdminSection.jsx'

const FEATURES = [
  ['hasIssues', 'Issues'],
  ['hasWiki', 'Wiki'],
  ['hasProjects', 'Projects'],
  ['hasDiscussions', 'Discussions'],
]
const MERGES = [
  ['allowMergeCommit', 'Allow merge commits'],
  ['allowSquashMerge', 'Allow squash merging'],
  ['allowRebaseMerge', 'Allow rebase merging'],
  ['deleteBranchOnMerge', 'Delete branches once merged'],
]

// Internal is an enterprise's: its members see it. Its button makes it private.
const VISIBILITY = {
  public: { label: 'Public', text: 'Anyone can see this repository.' },
  private: { label: 'Private', text: 'Only people with access can see this repository.' },
  internal: { label: 'Internal', text: 'Members of its enterprise can see this repository.' },
}

// Description, topics, visibility, default branch, features, merge options and archiving.
export function RepoSettings({ repo, confirm }) {
  const data = useAdminData(`settings:${repo}`, () => repoSettings(repo))
  return (
    <Loaded ready={data.ready} retry={data.retry} what="the settings" rows={4}>
      {(settings) => (
        <SettingsForm
          repo={repo}
          settings={settings}
          onSettings={(next) => data.setData(() => next)}
          reload={data.reload}
          confirm={confirm}
        />
      )}
    </Loaded>
  )
}

function SettingsForm({ repo, settings, onSettings, reload, confirm }) {
  const { busy, note, run, say } = useAdminAction()
  const [description, setDescription] = useState(settings.description ?? '')
  const [topics, setTopicsText] = useState(settings.topics.join(', '))
  const locked = busy || settings.archived

  const update = (changes, done) =>
    run(async () => onSettings(await updateRepo(repo, changes)), done)
  const saveTopics = (event) => {
    event.preventDefault()
    const list = topics.split(/[\s,]+/).filter(Boolean)
    run(async () => {
      await setTopics(repo, list)
      onSettings({ ...settings, topics: list })
    }, 'Saved the topics.')
  }
  const toPublic = settings.visibility === 'private'
  const changeVisibility = () =>
    confirm({
      title: `Make ${repo} ${toPublic ? 'public' : 'private'}?`,
      effect: toPublic
        ? 'Anyone on the internet can then see its code, issues and full history.'
        : `Only people with access can then see it.${settings.visibility === 'public' ? ' Others lose their stars and watches.' : ''}`,
      confirmLabel: toPublic ? 'Make public' : 'Make private',
      typeToConfirm: toPublic ? repo : null,
      onConfirm: async () => {
        onSettings(await updateRepo(repo, { visibility: toPublic ? 'public' : 'private' }))
        say(`${repo} is now ${toPublic ? 'public' : 'private'}.`)
      },
    })
  const archive = () =>
    confirm({
      title: `Archive ${repo}?`,
      effect:
        'It becomes read-only: no pushes, issues or pull requests until it’s unarchived on github.com.',
      confirmLabel: 'Archive',
      onConfirm: async () => {
        await archiveRepo(repo)
        say(`Archived ${repo}.`)
        reload()
      },
    })

  return (
    <div className="space-y-4">
      {settings.archived && (
        <p className="rounded-lg bg-amber-50 px-3 py-2 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-100">
          <span aria-hidden="true">⚠ </span>
          This repository is archived, so it’s read-only. Unarchive it on github.com to change it.
        </p>
      )}
      <form
        className="space-y-1"
        onSubmit={(event) => {
          event.preventDefault()
          update({ description }, 'Saved the description.')
        }}
      >
        <label className={caption} htmlFor={`${repo}-description`}>
          Description
        </label>
        <span className="flex gap-2">
          <input
            id={`${repo}-description`}
            value={description}
            onChange={(event) => setDescription(event.target.value)}
            disabled={settings.archived}
            className={field}
          />
          <button type="submit" disabled={locked} className={smallButton}>
            Save
          </button>
        </span>
      </form>
      <form className="space-y-1" onSubmit={saveTopics}>
        <label className={caption} htmlFor={`${repo}-topics`}>
          Topics, separated by commas
        </label>
        <span className="flex gap-2">
          <input
            id={`${repo}-topics`}
            value={topics}
            onChange={(event) => setTopicsText(event.target.value)}
            disabled={settings.archived}
            spellCheck={false}
            autoCapitalize="off"
            className={field}
          />
          <button type="submit" disabled={locked} className={smallButton}>
            Save
          </button>
        </span>
      </form>
      <div className="space-y-1">
        <label className={caption} htmlFor={`${repo}-branch`}>
          Default branch
        </label>
        <select
          id={`${repo}-branch`}
          value={settings.defaultBranch}
          disabled={locked}
          onChange={(event) =>
            update(
              { defaultBranch: event.target.value },
              `The default branch is now ${event.target.value}.`,
            )
          }
          className={field}
        >
          {settings.branches.map((branch) => (
            <option key={branch}>{branch}</option>
          ))}
        </select>
      </div>
      <Checks
        legend="Features"
        items={FEATURES}
        settings={settings}
        disabled={locked}
        onChange={(key, value) => update({ [key]: value }, 'Saved.')}
      />
      <Checks
        legend="Pull requests"
        items={MERGES}
        settings={settings}
        disabled={locked}
        onChange={(key, value) => update({ [key]: value }, 'Saved.')}
      />
      <div className="flex flex-wrap items-center gap-2">
        <p className="min-w-0 flex-1 text-sm">
          {VISIBILITY[settings.visibility]?.label ?? settings.visibility}
          <span className={`${muted} block`}>{VISIBILITY[settings.visibility]?.text}</span>
        </p>
        <button type="button" disabled={locked} onClick={changeVisibility} className={smallButton}>
          {toPublic ? 'Make public…' : 'Make private…'}
        </button>
        {!settings.archived && (
          <button
            type="button"
            disabled={busy}
            onClick={archive}
            className={`${smallButton} text-red-700 dark:text-red-300`}
          >
            Archive…
          </button>
        )}
      </div>
      <ActionNote note={note} />
    </div>
  )
}

// A group of yes/no settings, each saved as it's ticked.
function Checks({ legend, items, settings, disabled, onChange }) {
  return (
    <fieldset className="space-y-1">
      <legend className={caption}>{legend}</legend>
      {items.map(([key, label]) => (
        <label
          key={key}
          className="flex min-h-8 items-center gap-2 text-sm pointer-coarse:min-h-11"
        >
          <input
            type="checkbox"
            checked={Boolean(settings[key])}
            disabled={disabled}
            onChange={(event) => onChange(key, event.target.checked)}
            className="size-4 accent-indigo-600"
          />
          {label}
        </label>
      ))}
    </fieldset>
  )
}
