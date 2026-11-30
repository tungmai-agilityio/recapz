import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import { Members } from './Members'

afterEach(() => { cleanup(); vi.unstubAllGlobals() })

const data = {
  members: [
    { id: 'u1', email: 'ana@example.com', name: 'Ana', role: 'admin', meetings: 4 },
    { id: 'u2', email: 'bo@example.com', name: null, role: 'member', meetings: 0 },
  ],
  invites: [{ email: 'cy@example.com', role: 'member', created_at: 1 }],
}

function run(calls: string[] = [], fail?: Response, role = 'admin', email = 'off') {
  vi.stubGlobal('fetch', vi.fn(async (u: string, init?: RequestInit) => {
    calls.push(`${init?.method ?? 'GET'} ${u}${typeof init?.body === 'string' ? ' ' + init.body : ''}`)
    if (u === '/api/me') return new Response(JSON.stringify({ email: 'ana@example.com', name: 'Ana', role }))
    if (u === '/api/settings/default-share') return new Response(JSON.stringify({ share: 'attendees' }))
    if (u === '/api/settings/sign-in-policy' && !init?.method) return new Response(JSON.stringify({ policy: 'invited', domain: null }))
    if (init?.method && fail) return fail
    if (u === '/api/settings/sign-in-policy') return new Response(init?.body as string)
    if (init?.method === 'POST') return new Response(JSON.stringify({ link: 'https://x.test/', email }), { status: 201 })
    if (init?.method) return new Response(null, { status: 204 })
    return new Response(JSON.stringify(data))
  }))
  render(<QueryClientProvider client={new QueryClient()}><Members /></QueryClientProvider>)
}

test('lists members and the pending invite; you cannot remove yourself', async () => {
  run()
  const table = await screen.findByRole('table', { name: 'Members' })
  expect(within(table).getAllByRole('row').length).toBe(4)
  expect((within(table).getByLabelText('Role of Ana') as HTMLSelectElement).value).toBe('admin')
  expect(within(table).getByText('Pending')).toBeTruthy()
  expect(within(table).queryByRole('button', { name: 'Remove Ana' })).toBeNull()
  expect(within(table).getByRole('button', { name: 'Remove bo@example.com' })).toBeTruthy()
  expect(within(table).getByRole('button', { name: 'Cancel invite for cy@example.com' })).toBeTruthy()
})

test('a member gets a notice and the members API is never requested', async () => {
  const calls: string[] = []
  run(calls, undefined, 'member')
  expect(await screen.findByText('Only an admin can manage members.')).toBeTruthy()
  expect(calls).toEqual(['GET /api/me'])
})

test('default sharing shows the saved value and a change sends PUT', async () => {
  const calls: string[] = []
  run(calls)
  expect((await screen.findByLabelText('Attendees') as HTMLInputElement).checked).toBe(true)
  fireEvent.click(screen.getByLabelText('Everyone in the workspace'))
  await waitFor(() => expect(calls).toContain('PUT /api/settings/default-share {"share":"workspace"}'))
})

test('the sign-in rule defaults to invited only; a domain is saved, then switched on', async () => {
  const calls: string[] = []
  run(calls)
  expect((await screen.findByLabelText(/Invited accounts only/) as HTMLInputElement).checked).toBe(true)
  fireEvent.change(screen.getByLabelText('Allowed email domain'), { target: { value: 'example.com' } })
  fireEvent.click(screen.getByRole('button', { name: 'Save domain' }))
  await waitFor(() => expect(calls).toContain('PUT /api/settings/sign-in-policy {"policy":"invited","domain":"example.com"}'))
  fireEvent.click(await screen.findByLabelText(/anyone with a Google Workspace account/))
  await waitFor(() => expect(calls).toContain('PUT /api/settings/sign-in-policy {"policy":"domain","domain":"example.com"}'))
})

test('a refused domain shows the server reason next to the field', async () => {
  run([], new Response('domain must look like example.com', { status: 400 }))
  fireEvent.change(await screen.findByLabelText('Allowed email domain'), { target: { value: '@x' } })
  fireEvent.click(screen.getByRole('button', { name: 'Save domain' }))
  expect((await screen.findByRole('alert')).textContent).toBe('domain must look like example.com')
})

test('changing a role sends PATCH', async () => {
  const calls: string[] = []
  run(calls)
  fireEvent.change(await screen.findByLabelText('Role of bo@example.com'), { target: { value: 'admin' } })
  await waitFor(() => expect(calls).toContain('PATCH /api/members/u2 {"role":"admin"}'))
})

test('your own role cannot be changed', async () => {
  run()
  expect((await screen.findByLabelText('Role of Ana') as HTMLSelectElement).disabled).toBe(true)
  expect((screen.getByLabelText('Role of bo@example.com') as HTMLSelectElement).disabled).toBe(false)
})

test('remove confirms inline, then sends DELETE; Keep sends nothing', async () => {
  const calls: string[] = []
  run(calls)
  fireEvent.click(await screen.findByRole('button', { name: 'Remove bo@example.com' }))
  fireEvent.click(screen.getByRole('button', { name: 'Keep' }))
  expect(calls.filter((c) => c.startsWith('DELETE')).length).toBe(0)
  fireEvent.click(screen.getByRole('button', { name: 'Remove bo@example.com' }))
  fireEvent.click(screen.getByRole('button', { name: 'Confirm: Remove bo@example.com' }))
  await waitFor(() => expect(calls).toContain('DELETE /api/members/u2'))
})

test('cancel invite confirms, then deletes by email', async () => {
  const calls: string[] = []
  run(calls)
  fireEvent.click(await screen.findByRole('button', { name: 'Cancel invite for cy@example.com' }))
  fireEvent.click(screen.getByRole('button', { name: 'Confirm: Cancel invite for cy@example.com' }))
  await waitFor(() => expect(calls).toContain('DELETE /api/members/invites/cy%40example.com'))
})

test('invite posts email and role, shows the link and Copy link copies it', async () => {
  const calls: string[] = []
  const write = vi.fn(async () => {})
  vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText: write } })
  run(calls)
  fireEvent.change(await screen.findByLabelText('Email'), { target: { value: ' dee@example.com ' } })
  fireEvent.change(screen.getByLabelText('Role'), { target: { value: 'admin' } })
  fireEvent.click(screen.getByRole('button', { name: 'Invite' }))
  await waitFor(() => expect(calls).toContain('POST /api/members/invites {"email":"dee@example.com","role":"admin"}'))
  expect((await screen.findByRole('status')).textContent).toContain('Invite saved. Email is not set up, so share this link:')
  fireEvent.click(await screen.findByRole('button', { name: 'Copy link' }))
  await waitFor(() => expect(write).toHaveBeenCalledWith('https://x.test/'))
})

test.each([
  ['sent', 'Invite emailed to dee@example.com. You can also share this link: https://x.test/'],
  ['failed', 'Invite saved, but the email to dee@example.com could not be sent. Share this link: https://x.test/'],
])('an invite whose email was %s says so', async (email, text) => {
  run([], undefined, 'admin', email)
  fireEvent.change(await screen.findByLabelText('Email'), { target: { value: 'dee@example.com' } })
  fireEvent.click(screen.getByRole('button', { name: 'Invite' }))
  expect((await screen.findByRole('status')).textContent).toBe(`${text}Copy link`)
})

test('a bad email is refused locally; a server refusal shows next to the field', async () => {
  const calls: string[] = []
  run(calls, new Response('already a member of this workspace', { status: 409 }))
  fireEvent.change(await screen.findByLabelText('Email'), { target: { value: 'nope' } })
  fireEvent.click(screen.getByRole('button', { name: 'Invite' }))
  expect((await screen.findByRole('alert')).textContent).toBe('Enter a valid email.')
  expect(calls.filter((c) => c.startsWith('POST')).length).toBe(0)
  fireEvent.change(screen.getByLabelText('Email'), { target: { value: 'bo@example.com' } })
  fireEvent.click(screen.getByRole('button', { name: 'Invite' }))
  await waitFor(() => expect(screen.getByRole('alert').textContent).toBe('already a member of this workspace'))
})
