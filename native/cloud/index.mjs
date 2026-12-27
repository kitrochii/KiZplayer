import { isIPv6 } from 'node:net';
import telegram from 'teleproto';
import { sync } from './sync.mjs';
import { createVault, credentials } from './vault.mjs';

const { Api, errors, Logger, sessions, TelegramClient } = telegram;

export function createClient(saved, { apiId, apiHash }) {
  let session;
  try {
    session = new sessions.StringSession(saved ?? '');
  } catch {
    throw Error('relogin');
  }
  const address = session.serverAddress;
  if (address?.includes(':') && !isIPv6(address)) throw Error('relogin');
  return new TelegramClient(session, apiId, apiHash, {
    deviceModel: process.env.KIZPLAYER_NAME ?? 'KiZPlayer NEO',
    appVersion: process.env.KIZPLAYER_VERSION,
    baseLogger: new Logger('none'),
    catchUp: false,
    connectionRetries: 2,
    floodSleepThreshold: 0,
  });
}

function phoneNumber(input) {
  const number = typeof input === 'string' ? input.replace(/[\s()-]/g, '') : '';
  if (!/^\+[0-9]{7,15}$/.test(number)) throw Error('phone');
  return number;
}

async function login(client, api, phoneNumber, prompt) {
  const sent = await client.sendCode(api, phoneNumber);
  if (!sent.phoneCodeHash || sent.emailRequired) throw Error('code');
  for (let attempt = 0; attempt < 3; attempt++) {
    const code = (await prompt('code')).trim();
    if (!code) continue;
    try {
      const field = sent.emailCodeSent
        ? { emailVerification: new Api.EmailVerificationCode({ code }) }
        : { phoneCode: code };
      const auth = await client.invoke(new Api.auth.SignIn({
        phoneNumber, phoneCodeHash: sent.phoneCodeHash, ...field,
      }));
      if (!(auth instanceof Api.auth.Authorization)) throw Error('code');
      return;
    } catch (error) {
      if (error instanceof errors.PhoneCodeInvalidError) continue;
      if (!(error instanceof errors.SessionPasswordNeededError)) throw error;
      await client.signInWithPassword(api, {
        password: () => prompt('password'),
        onError(error) { throw error; },
      });
      return;
    }
  }
  throw Error('code');
}

export async function execute(action, data, prompt, { api, vault, makeClient = createClient }) {
  if (!['link', 'sync', 'unlink'].includes(action)) throw Error('client');
  const phone = action === 'link' ? phoneNumber(data) : undefined;
  const state = action === 'link' ? {} : vault.lookup();
  const client = makeClient(state.session, api);
  try {
    await client.connect();
    if (action === 'unlink') {
      await client.invoke(new Api.auth.LogOut());
      vault.clear();
      return true;
    }
    if (action === 'link') {
      await login(client, api, phone, prompt);
      try {
        vault.resetBase();
        vault.store({ session: client.session.save() });
      } catch (error) {
        await client.invoke(new Api.auth.LogOut());
        throw error;
      }
      return true;
    }
    await client.invoke(new Api.updates.GetState());
    return await sync(client, state, data, vault);
  } catch (error) {
    if (error instanceof errors.FloodWaitError) throw Error('wait');
    if (error instanceof errors.PhoneNumberInvalidError) throw Error('phone');
    if (error instanceof errors.PhoneCodeExpiredError || error instanceof errors.PasswordHashInvalidError) {
      throw Error('code');
    }
    if (error instanceof errors.UnauthorizedError || error instanceof errors.AuthKeyDuplicatedError) {
      if (action === 'unlink') {
        vault.clear();
        return true;
      }
      throw Error('relogin');
    }
    throw error;
  } finally {
    await client.destroy();
  }
}

export async function run(action, data, prompt) {
  const root = process.env.KIZ_DATA;
  if (!root) throw Error('client');
  return execute(action, data, prompt, { api: credentials(root), vault: createVault(root) });
}
