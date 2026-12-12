import { Readable } from "node:stream";
import { createReadStream, statSync } from "node:fs";

export type BucketObject = { Key?: string; LastModified?: Date; Size?: number };

// https://docs.aws.amazon.com/sdk-for-javascript/v3/developer-guide/javascript_s3_code_examples.html
// https://docs.railway.com/storage-buckets (new buckets use virtual-hosted URLs)
export async function s3Store(prefix: "BACKUP" | "CARD_IMAGES") {
  const { S3Client, GetObjectCommand, PutObjectCommand, ListObjectsV2Command, DeleteObjectsCommand } = await import("@aws-sdk/client-s3");
  const value = (key: string) => {
    const v = process.env[`${prefix}_S3_${key}`];
    if (!v) throw new Error(`Missing ${prefix}_S3_${key}`);
    return v;
  };
  const Bucket = value("BUCKET");
  if (prefix === "BACKUP" && Bucket.startsWith("card-images-production-"))
    throw new Error("Refusing backups to the image bucket");
  if (prefix === "CARD_IMAGES" && (!Bucket.startsWith("card-images-production-") || Bucket === process.env.BACKUP_S3_BUCKET))
    throw new Error("Expected the dedicated card image bucket");
  const client = new S3Client({ endpoint: value("ENDPOINT"), region: "auto", forcePathStyle: prefix === "BACKUP",
    credentials: { accessKeyId: value("ACCESS_KEY"), secretAccessKey: value("SECRET_KEY") } });
  return {
    async upload(body: string | Buffer, Key: string, ContentType = "application/vnd.sqlite3", replace = false) {
      const Body = typeof body === "string" ? createReadStream(body) : body;
      const ContentLength = typeof body === "string" ? statSync(body).size : body.length;
      await client.send(new PutObjectCommand({ Bucket, Key, Body, ContentLength, ContentType, IfNoneMatch: replace ? undefined : "*" }));
    },
    async read(Key: string, limit = 2 * 1024 * 1024) {
      const signal = AbortSignal.timeout(10_000);
      const { Body } = await client.send(new GetObjectCommand({ Bucket, Key }), { abortSignal: signal });
      if (!(Body instanceof Readable)) throw new Error("Missing object body");
      const chunks: Buffer[] = [];
      let size = 0;
      const stop = () => Body.destroy();
      signal.addEventListener("abort", stop, { once: true });
      try {
        for await (const chunk of Body) {
          size += chunk.length;
          if (size > limit) throw new Error("Oversized object");
          chunks.push(chunk);
        }
        signal.throwIfAborted();
        return Buffer.concat(chunks);
      } finally { signal.removeEventListener("abort", stop); }
    },
    async list() {
      const objects: BucketObject[] = []; let ContinuationToken: string | undefined;
      do {
        const page = await client.send(new ListObjectsV2Command({ Bucket, Prefix: prefix === "BACKUP" ? "backups/" : undefined, ContinuationToken }));
        objects.push(...page.Contents ?? []);
        ContinuationToken = page.IsTruncated ? page.NextContinuationToken : undefined;
        if (page.IsTruncated && !ContinuationToken) throw new Error("S3 listing was truncated without a continuation token");
      } while (ContinuationToken);
      return objects;
    },
    async remove(keys: string[]) {
      for (let i = 0; i < keys.length; i += 1000) {
        const result = await client.send(new DeleteObjectsCommand({ Bucket, Delete: { Objects: keys.slice(i, i + 1000).map(Key => ({ Key })), Quiet: true } }));
        if (result.Errors?.length) throw new Error("S3 deletion failed");
      }
    },
    close() { client.destroy(); },
  };
}
