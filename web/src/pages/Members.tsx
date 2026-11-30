import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { cancelInvite, getDefaultShare, getMe, getMembers, getSignInPolicy, inviteMember, putDefaultShare, putSignInPolicy, removeMember, setMemberRole, Unauthorized, type DefaultShare, type InviteEmail, type Role } from '../api'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Face } from '../ui/Face'
import { Field, inputClass } from '../ui/Field'
import { PageHead } from '../ui/PageHead'
import { Cell, Row, Table } from '../ui/Table'
import { useToast } from '../ui/toast-context'

/** Pulls the select's box left so its text lines up with the column header (header and cells pad 10px). */
const inCell = `${inputClass} @2xl:-ml-[11px]`
/** The server's refusal text without its leading status code ("409 a workspace needs ..."). */
const reason = (e: unknown, fallback: string) => (e instanceof Error ? e.message.replace(/^\d+\s+/, '') : '') || fallback
/** What the invite notice says before the link, by whether the server emailed it. */
const sentText = (r: { to: string; email: InviteEmail }) => ({
  sent: `Invite emailed to ${r.to}. You can also share this link:`,
  off: 'Invite saved. Email is not set up, so share this link:',
  failed: `Invite saved, but the email to ${r.to} could not be sent. Share this link:`,
})[r.email]

const SHARES: { value: DefaultShare; label: string }[] = [
  { value: 'owner', label: 'Only the owner' },
  { value: 'attendees', label: 'Attendees' },
  { value: 'workspace', label: 'Everyone in the workspace' },
]

function DefaultSharing() {
  const qc = useQueryClient()
  const toast = useToast()
  const q = useQuery({ queryKey: ['default-share'], queryFn: getDefaultShare })
  const save = useMutation({
    mutationFn: putDefaultShare,
    onSuccess: (r) => { qc.setQueryData(['default-share'], r); toast('Default sharing saved') },
    onError: (e) => toast(reason(e, 'Could not save.')),
  })
  if (!q.data) return null
  return (
    <fieldset className="frame flex flex-col gap-2 text-sm" disabled={save.isPending}>
      <legend className="font-semibold">Default sharing</legend>
      <p className="text-mute">Who can see a new meeting besides its owner. Existing meetings keep their sharing.</p>
      {SHARES.map((s) => (
        <label key={s.value} className="flex items-center gap-2">
          <input type="radio" name="default-share" value={s.value} checked={q.data.share === s.value} onChange={() => save.mutate(s.value)} />
          {s.label}
        </label>
      ))}
    </fieldset>
  )
}

function SignInRule() {
  const qc = useQueryClient()
  const toast = useToast()
  const q = useQuery({ queryKey: ['sign-in-policy'], queryFn: getSignInPolicy })
  const [domain, setDomain] = useState<string | null>(null)
  const [error, setError] = useState('')
  const save = useMutation({
    mutationFn: putSignInPolicy,
    onSuccess: (r) => { qc.setQueryData(['sign-in-policy'], r); setDomain(null); setError(''); toast('Sign-in rule saved') },
    onError: (e) => setError(reason(e, 'Could not save.')),
  })
  if (!q.data) return null
  const shown = domain ?? q.data.domain ?? ''
  const byDomain = q.data.policy === 'domain'
  return (
    <fieldset className="frame flex flex-col gap-2 text-sm" disabled={save.isPending}>
      <legend className="font-semibold">Who can sign in</legend>
      <p className="text-mute">Google sign-in only. No passwords are stored.</p>
      <label className="flex items-start gap-2">
        <input type="radio" name="sign-in" className="mt-1" checked={!byDomain} onChange={() => save.mutate({ policy: 'invited', domain: q.data.domain })} />
        <span>Invited accounts only<span className="block text-xs text-mute">Recommended. Only invited Google accounts can join.</span></span>
      </label>
      <label className="flex items-start gap-2">
        <input type="radio" name="sign-in" className="mt-1" checked={byDomain} onChange={() => shown && save.mutate({ policy: 'domain', domain: shown })} disabled={!shown && !byDomain} />
        <span>Invited accounts, and anyone with a Google Workspace account at the domain below<span className="block text-xs text-mute">They join as Member. The domain must match exactly: sub-domains and look-alikes are refused.</span></span>
      </label>
      <form className="flex flex-wrap items-end gap-2" onSubmit={(e) => { e.preventDefault(); save.mutate({ policy: q.data.policy, domain: shown }) }}>
        <Field label="Allowed email domain" hint="Without the @, like company.com. Personal Google accounts never match." error={error}>
          {(p) => <input {...p} className={inputClass} value={shown} onChange={(e) => { setDomain(e.target.value); setError('') }} placeholder="company.com" autoComplete="off" />}
        </Field>
        <Button type="submit" disabled={domain === null}>Save domain</Button>
      </form>
    </fieldset>
  )
}

export function Members() {
  const qc = useQueryClient()
  const toast = useToast()
  const me = useQuery({ queryKey: ['me'], queryFn: getMe })
  const list = useQuery({ queryKey: ['members'], queryFn: getMembers, enabled: me.data?.role === 'admin' })
  const refresh = () => qc.invalidateQueries({ queryKey: ['members'] })
  const [email, setEmail] = useState('')
  const [role, setRole] = useState<Role>('member')
  const [sent, setSent] = useState<{ link: string; to: string; email: InviteEmail } | null>(null)
  // An id or an invite email: the row whose Remove or Cancel invite waits for its inline confirm.
  const [confirm, setConfirm] = useState<string | null>(null)
  const [error, setError] = useState('')

  const invite = useMutation({
    mutationFn: () => inviteMember(email.trim(), role),
    onSuccess: (r) => { setSent({ ...r, to: email.trim() }); setEmail(''); setError(''); return refresh() },
    onError: (e) => setError(reason(e, 'Could not invite.')),
  })
  const change = useMutation({
    mutationFn: (v: { id: string; role: Role }) => setMemberRole(v.id, v.role),
    onSuccess: () => toast('Role changed'),
    onError: (e) => toast(reason(e, 'Could not change the role.')),
    onSettled: refresh,
  })
  const drop = useMutation({
    mutationFn: (key: string) => (key.includes('@') ? cancelInvite(key) : removeMember(key)),
    onSuccess: () => { setConfirm(null); return refresh() },
    onError: (e) => { setConfirm(null); toast(reason(e, 'Could not remove.')) },
  })
  const submit = (e: FormEvent) => {
    e.preventDefault()
    if (!email.includes('@')) return setError('Enter a valid email.')
    invite.mutate()
  }
  const copy = async () => {
    try { await navigator.clipboard.writeText(sent?.link ?? ''); toast('Link copied') } catch { toast('Could not copy. Select the link and copy it.') }
  }

  const ask = (key: string, label: string, aria: string) => confirm === key
    ? (
      <span className="flex flex-wrap items-center gap-2">
        <Button variant="danger" disabled={drop.isPending} onClick={() => drop.mutate(key)} aria-label={`Confirm: ${aria}`}>Yes, {label.toLowerCase()}</Button>
        <Button onClick={() => setConfirm(null)}>Keep</Button>
      </span>
    )
    : <Button variant="danger" onClick={() => setConfirm(key)} aria-label={aria}>{label}</Button>

  if (me.data && me.data.role !== 'admin')
    return <section className="flex flex-col gap-7"><PageHead title="Members" /><p className="text-mute">Only an admin can manage members.</p></section>

  return (
    <section className="flex flex-col gap-7">
      <PageHead title="Members" lede="Invite people by email: they get the link by email (or you share it) and sign in with Google as that email to join." />
      <form onSubmit={submit} noValidate className="frame flex flex-wrap items-start gap-3" aria-label="Invite">
        <div className="min-w-56 flex-1 max-sm:basis-full">
          <Field label="Email" error={error}>
            {(p) => <input {...p} type="email" className={`${inputClass} w-full`} value={email} onChange={(e) => setEmail(e.target.value)} />}
          </Field>
        </div>
        <Field label="Role">
          {(p) => (
            <select {...p} className={inputClass} value={role} onChange={(e) => setRole(e.target.value as Role)}>
              <option value="member">Member</option><option value="admin">Admin</option>
            </select>
          )}
        </Field>
        <div className="flex flex-col gap-1.5">
          <span aria-hidden className="text-sm select-none">&nbsp;</span>
          <Button type="submit" variant="primary" disabled={invite.isPending}>Invite</Button>
        </div>
        {sent && (
          <p role="status" className="flex w-full flex-wrap items-center gap-2 text-sm text-ink-2">
            <span className="min-w-0 break-all">{sentText(sent)} <b className="text-ink">{sent.link}</b></span>
            <Button onClick={copy}>Copy link</Button>
          </p>
        )}
      </form>
      {me.data?.role === 'admin' && <DefaultSharing />}
      {me.data?.role === 'admin' && <SignInRule />}
      {list.isError && !(list.error instanceof Unauthorized) && <p role="alert" className="text-sm text-bad">Could not load the members.</p>}
      {list.data && (
        <div className="frame">
          <Table label="Members" head={['Member', 'Email', 'Role', 'Meetings', '']}>
            {list.data.members.map((m) => {
              const you = m.email === me.data?.email
              const name = m.name || m.email
              return (
                <Row key={m.id}>
                  <Cell label="Member" className="font-semibold @max-2xl:col-span-2"><span className="flex items-center gap-2.5"><Face name={name} speaker={null} size={28} />{name}{you && <Badge>You</Badge>}</span></Cell>
                  <Cell label="Email" className="break-all text-ink-2 @max-2xl:col-span-2">{m.email}</Cell>
                  <Cell label="Role">
                    <select aria-label={`Role of ${name}`} className={inCell} value={m.role} disabled={change.isPending || you}
                      onChange={(e) => change.mutate({ id: m.id, role: e.target.value as Role })}>
                      <option value="member">Member</option><option value="admin">Admin</option>
                    </select>
                  </Cell>
                  <Cell label="Meetings">{m.meetings}</Cell>
                  <Cell className="@max-2xl:col-span-2">{!you && ask(m.id, 'Remove', `Remove ${name}`)}</Cell>
                </Row>
              )
            })}
            {list.data.invites.map((i) => (
              <Row key={i.email}>
                <Cell label="Member" className="font-semibold @max-2xl:col-span-2"><span className="flex items-center gap-2.5"><Face name={i.email} speaker={null} size={28} />{i.email}<Badge tone="signal">Pending</Badge></span></Cell>
                <Cell label="Email" className="break-all text-ink-2 @max-2xl:col-span-2">{i.email}</Cell>
                <Cell label="Role">
                  <select aria-label={`Role of ${i.email}`} className={inCell} value={i.role} disabled>
                    <option value="member">Member</option><option value="admin">Admin</option>
                  </select>
                </Cell>
                <Cell label="Meetings"><span className="text-mute">0</span></Cell>
                <Cell className="@max-2xl:col-span-2">{ask(i.email, 'Cancel invite', `Cancel invite for ${i.email}`)}</Cell>
              </Row>
            ))}
          </Table>
          <p className="mt-3 text-xs text-mute">Removing a member signs them out and moves their meetings to you.</p>
        </div>
      )}
    </section>
  )
}
