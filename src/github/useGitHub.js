import { useEffect, useState } from 'react'
import { githubAdminInfo, onAdminInfo } from './admin.js'
import { githubInfo, githubStatus, onGitHubChanged, onGitHubStatus } from './github.js'

const REFRESHED = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

// "Last refreshed …", or that it hasn't yet this session.
export function lastRefreshedText(status) {
  if (status?.refreshing) return 'Refreshing…'
  if (status?.lastRefreshed) {
    return `Last refreshed ${REFRESHED.format(new Date(status.lastRefreshed * 1000))}`
  }
  return 'Not refreshed yet'
}

// The mirror's status, kept current; null until known.
export function useGitHubStatus() {
  const [status, setStatus] = useState(null)
  useEffect(() => {
    let current = true
    // An update heard first is newer than the answer to the first ask.
    let heard = false
    const stop = onGitHubStatus((next) => {
      heard = true
      if (current) setStatus(next)
    })
    githubStatus().then(
      (first) => current && !heard && setStatus(first),
      () => {},
    )
    return () => {
      current = false
      stop.then((unlisten) => unlisten())
    }
  }, [])
  return [status, setStatus]
}

// The repositories brought in, read again with `version`; none until known.
export function useIssueRepos(version) {
  const [repos, setRepos] = useState(NO_REPOS)
  useEffect(() => {
    let current = true
    githubInfo().then(
      (info) => current && setRepos((shown) => (same(shown, info.repos) ? shown : info.repos)),
      () => {},
    )
    return () => {
      current = false
    }
  }, [version])
  return repos
}

const NO_REPOS = []
const same = (a, b) => a.length === b.length && a.every((repo, at) => repo === b[at])

// Whether an admin token is set, following Settings; false until known or when unreadable.
export function useAdminTokenSet() {
  const [set, setSet] = useState(false)
  useEffect(() => {
    let current = true
    // A change heard first is newer than the answer to the first ask.
    let heard = false
    const stop = onAdminInfo((info) => {
      heard = true
      setSet(info.token !== 'none')
    })
    githubAdminInfo().then(
      (info) => current && !heard && setSet(info.token !== 'none'),
      () => {},
    )
    return () => {
      current = false
      stop()
    }
  }, [])
  return set
}

// A number that goes up each time the mirror changes, for reads to depend on.
export function useMirrorVersion() {
  const [version, setVersion] = useState(0)
  useEffect(() => {
    let current = true
    const stop = onGitHubChanged(() => current && setVersion((seen) => seen + 1))
    return () => {
      current = false
      stop.then((unlisten) => unlisten())
    }
  }, [])
  return version
}
