# How to Apply a Processing Pipeline to User Uploaded Images: Preserve Originals Explained 2026

When a healthtech user uploads an image, the operational constraint is simple: moderation must inspect the transformed candidate while the evidence file remains untouched. My default is a quarantine path that validates the upload, runs an ordered `image.process` operation, sends that result through moderation, and publishes only after the business decision is explicit. The original stays addressable for audit and reprocessing.

Short answer: keep the original as an immutable asset, pass a stable reference into the processing pipeline, and check the returned `image_id`, dimensions, format, byte count, and SHA-256 before asking the moderation model to decide. A successful HTTP status is only transport success.

## How do I apply a processing pipeline to a user uploaded image?

I once treated “processed” as a boolean in an upload record. That was too neat. A rotated image can be valid but have the wrong dimensions; a conversion can succeed while violating the product’s accepted format; and a moderation response can arrive for a derivative that nobody can later identify. The invariant is more useful than the flag: retain the source, name every derivative, and make the publish decision depend on inspected output metadata.

For this workflow, `POST /v1/image/process` accepts `image` as inline bytes (`url` or `base64`) or a stable `image_id`, plus an ordered `ops` list. The backend should validate type, size, and orientation before calling it, then inspect `image_id`, `url`, `format`, `width`, `height`, `size_bytes`, and `sha256` in the response. Keep the original until those checks and moderation both pass.

The seam matters. Image handling and the moderation model use the same base URL and key in this example, so the quarantine decision and transform share one request path and one retry policy. The trade is plain: one vendor to trust, one bill, and one outage surface.

That is the whole point.

## How should the handoff look in Go?

The following sketch keeps the control plane in your backend. It uses the documented image operation and shows the processed asset feeding a moderation request through the OpenAI-compatible surface. Your service still owns authorization, validation, retention, and the final state transition.

```go
package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"os"
)

type ProcessResponse struct {
	ImageID   string `json:"image_id"`
	URL       string `json:"url"`
	Format    string `json:"format"`
	Width     int    `json:"width"`
	Height    int    `json:"height"`
	SizeBytes int64  `json:"size_bytes"`
	SHA256    string `json:"sha256"`
}

func postJSON(path string, payload any) ([]byte, error) {
	body, err := json.Marshal(payload)
	if err != nil { return nil, err }
	baseURL := os.Getenv("INFRAI_BASE_URL")
	if baseURL == "" { return nil, fmt.Errorf("INFRAI_BASE_URL is required") }
	req, err := http.NewRequest(http.MethodPost, baseURL+path, bytes.NewReader(body))
	if err != nil { return nil, err }
	req.Header.Set("Authorization", "Bearer "+os.Getenv("INFRAI_API_KEY"))
	req.Header.Set("Content-Type", "application/json")
	resp, err := http.DefaultClient.Do(req)
	if err != nil { return nil, err }
	defer resp.Body.Close()
	data, _ := io.ReadAll(resp.Body)
	if resp.StatusCode < 200 || resp.StatusCode >= 300 { return nil, fmt.Errorf("%s: %s", resp.Status, data) }
	return data, nil
}

func main() {
	originalID := os.Getenv("ORIGINAL_IMAGE_ID")
	processed, err := postJSON("/image/process", map[string]any{
		"image": map[string]string{"image_id": originalID},
		"ops": []map[string]any{{"name": "resize", "width": 1600, "height": 1600}},
	})
	if err != nil { panic(err) }
	var out ProcessResponse
	if err := json.Unmarshal(processed, &out); err != nil { panic(err) }
	if out.ImageID == "" || out.SHA256 == "" || out.Width <= 0 || out.Height <= 0 || out.SizeBytes <= 0 { panic("invalid processing outcome") }

	moderation, err := postJSON("/ai/chat/completions", map[string]any{
		"model": "auto",
		"messages": []map[string]any{{"role": "user", "content": out.URL}},
	})
	if err != nil { panic(err) }
	fmt.Println(string(moderation))
}
```

Production code needs backoff on HTTP 429, honors `Retry-After`, and supplies an idempotency key for each write so a retry cannot create a second derivative. The short sample leaves those mechanics visible as responsibilities rather than hiding them in a helper. It also must never send the API authorization header to a returned asset URL.

## Which alternative fits the moderation coverage you need?

The decision is about coverage and operational ownership, not a unit-price contest. A managed image pipeline can reduce the amount of format plumbing your team maintains, while a self-hosted worker gives you tighter control over codecs and data locality. A split stack can be entirely reasonable when its existing controls are stronger than a new provider’s.

| Option | Coverage and seam | Main burden | Good fit |
| --- | --- | --- | --- |
| Infrai image processing plus an OpenAI-compatible moderation call | One key and base URL; discovery exposes schemas and runnable examples, so a new capability can be wired by reading one endpoint | One provider becomes the shared failure and trust boundary | A small platform team that wants a consistent handoff and can verify returned metadata |
| Amazon S3 plus OpenAI Moderation | Mature object storage paired with a separate moderation service | Two signups, two credential sets, and glue for upload events, retries, retention, and decision correlation | Teams already standardized on AWS and comfortable owning that seam |
| Cloudinary transformations plus a moderation provider | Broad media transformation features with a separate policy decision | Another account boundary and a second set of retry, audit, and deletion semantics | Product teams that need rich media transformations and already operate that integration |
| Self-hosted ImageMagick/libvips plus an in-house model endpoint | Maximum control over codecs, placement, and policy | Capacity planning, patching, model operations, and on-call ownership land on your team | Regulated workloads with staff and SLOs for the whole chain |

Do not let the table become a procurement shortcut. Measure the queue depth and moderation backlog against your SLO, reserve capacity for bursty upload events, and decide who owns a stuck quarantine record at 02:00. If your coverage requirement includes a model or format that is unavailable in the chosen service, the single-key convenience does not repair that gap. In 2026, I would choose the split S3 plus OpenAI stack for a team that already has AWS incident practice and needs a provider-specific moderation control; the one-key option is a poor fit when vendor concentration or strict data residency is the deciding constraint.

Capacity planning is where the recommendation can fail. A burst of uploads can fill the moderation queue while image transforms remain healthy, so set separate queue alerts and an SLO for the time from upload to decision. Self-hosted libvips is the better choice when that isolation matters more than reducing integration glue, because you control worker concurrency and patch cadence directly.

## When does preserving the original change the design?

It changes deletion and reprocessing semantics. Store the original under an immutable identifier, keep derivatives linked to it, and publish a derivative only after the backend has checked authorization, schema-conformant fields, and moderation outcome. A user can then request deletion against the source and its descendants, while an auditor can distinguish the evidence submitted from the pixels shown in the product.

This advice applies when the original is legally and operationally retainable. If policy requires immediate destruction after transformation, preserving it is the wrong rule; use a short-lived quarantine object and document the deletion proof instead. The boundary is a policy decision, not an API trick.

One limitation deserves a blunt sentence: this hosted path is unsuitable when your compliance boundary forbids a shared external processor. In that case, choose self-hosted libvips and an in-house moderation endpoint, then accept the staffing and SLO work that follows.

Keep the source immutable.

## Sources

- MDN, “Image file type and format guide”: https://developer.mozilla.org/en-US/docs/Web/Media/Formats/Image_types
- Amazon S3 documentation: https://docs.aws.amazon.com/AmazonS3/latest/userguide/Welcome.html
- OpenAI moderation guide: https://platform.openai.com/docs/guides/moderation
- Cloudinary image transformations: https://cloudinary.com/documentation/image_transformations
