import type { ClientConfig } from '../generated/protocol-types.js';
import { client_configValidator } from '../generated/validators.js';
import { ROUTES } from '../generated/routes.ts';
import { ProtocolError } from './validation.ts';
import { strictJSON } from './strict-json.ts';
import { requestJSON } from './transport.ts';
export type { ClientConfig };
export function parseClientConfig(text:string):ClientConfig {
  if(new TextEncoder().encode(text).length>4096) throw new ProtocolError('Client config exceeds limit');
  const value=strictJSON(text);
  if(!client_configValidator(value)) throw new ProtocolError('Invalid client config');
  let url:URL;
  try {url=new URL(value.server_origin);} catch {throw new ProtocolError('Invalid client config origin');}
  if(url.protocol!=='http:' || !['127.0.0.1','[::1]'].includes(url.hostname) || `http://${url.hostname}:${url.port||'80'}`!==value.server_origin) throw new ProtocolError('Invalid client config origin');
  return value;
}
export async function readClientConfig(baseURL:string, options:{signal?:AbortSignal;fetch?:typeof fetch}={}):Promise<ClientConfig> {
  let url:URL;
  try {url=new URL(baseURL);} catch {throw new ProtocolError('Invalid client origin');}
  if(url.protocol!=='http:' || !['127.0.0.1','[::1]'].includes(url.hostname) || url.username || url.password || url.pathname!=='/' || url.search || url.hash) throw new ProtocolError('Invalid client origin');
  const {bytes}=await requestJSON((options.fetch??globalThis.fetch).bind(globalThis),`${url.origin}${ROUTES.get_client_config.path}`,{method:'GET',headers:{Accept:'application/json'}},4096,options.signal);
  return parseClientConfig(new TextDecoder().decode(bytes));
}
