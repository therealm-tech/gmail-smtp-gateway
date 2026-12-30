# gmail-smtp-gateway

![Version: 0.1.0](https://img.shields.io/badge/Version-0.1.0-informational?style=flat-square) ![Type: application](https://img.shields.io/badge/Type-application-informational?style=flat-square) ![AppVersion: 0.1.0](https://img.shields.io/badge/AppVersion-0.1.0-informational?style=flat-square)

SMTP server that sends through the Gmail API with a send-only OAuth token.

The [root README](https://github.com/therealm-tech/gmail-smtp-gateway#deployment) has the install command and how to
get the credentials.

## Requirements

- **A Google OAuth client and a refresh token**, in Secrets you manage or in the values.
- **A certificate** for the name clients connect to, `<name>.<namespace>.svc` for instance, in a `kubernetes.io/tls`
  Secret.
- **A network plugin that enforces NetworkPolicies**: they are the only thing that decides who can send.

## Values

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| fullnameOverride | string | `nil` | Name of every object. Defaults to the release name, followed by the chart's when it is not part of it. |
| gateway | object | `{"affinity":{},"allowedSenders":[],"caCerts":{"existing":{"key":"ca-certificates.crt","kind":"ConfigMap","name":null},"inline":null},"extraEnv":[],"extraVolumeMounts":[],"extraVolumes":[],"google":{"clientId":null,"clientSecret":{"existingSecret":{"key":"client-secret","name":null},"value":null},"refreshToken":{"existingSecret":{"key":"refresh-token","name":null},"value":null}},"image":{"pullPolicy":"IfNotPresent","repository":"ghcr.io/therealm-tech/gmail-smtp-gateway","tag":null},"imagePullSecrets":[],"log":{"filter":"info","format":"text"},"maxConnections":16,"maxMessageSize":5242880,"networkPolicy":{"enabled":true,"from":[]},"nodeSelector":{},"podAnnotations":{},"podLabels":{},"podSecurityContext":{"fsGroup":65532,"runAsGroup":65532,"runAsNonRoot":true,"runAsUser":65532,"seccompProfile":{"type":"RuntimeDefault"}},"priorityClassName":null,"replicaCount":1,"resources":{"limits":{"ephemeral-storage":"64Mi","memory":"256Mi"},"requests":{"cpu":"10m","ephemeral-storage":"16Mi","memory":"32Mi"}},"revisionHistoryLimit":3,"securityContext":{"allowPrivilegeEscalation":false,"capabilities":{"drop":["ALL"]},"readOnlyRootFilesystem":true},"service":{"port":587,"type":"ClusterIP"},"serviceAccount":{"annotations":{},"create":true,"name":null},"tls":{"allowPlaintext":false,"secretName":null},"tolerations":[],"topologySpreadConstraints":[]}` | The SMTP server. |
| gateway.affinity | object | `{}` | Affinity of the pods. |
| gateway.allowedSenders | list | `[]` | Addresses a message may have in its `From` header. Required. Gmail replaces any other than the account's address and its "Send mail as" aliases. |
| gateway.caCerts.existing.key | string | `"ca-certificates.crt"` | Key of the bundle in that object. |
| gateway.caCerts.existing.kind | string | `"ConfigMap"` | Kind of the object that holds the bundle: `ConfigMap` or `Secret`. |
| gateway.caCerts.existing.name | string | `nil` | Name of an object you manage that holds the bundle. |
| gateway.caCerts.inline | string | `nil` | PEM bundle of certificate authorities to trust on top of the system's, stored in a generated Secret. Ignored when `existing.name` is set. |
| gateway.extraEnv | list | `[]` | Extra environment variables of the container. |
| gateway.extraVolumeMounts | list | `[]` | Extra volume mounts of the container. |
| gateway.extraVolumes | list | `[]` | Extra volumes of the pods. |
| gateway.google.clientId | string | `nil` | ID of the Google OAuth client, of type "Desktop app". Required. |
| gateway.google.clientSecret.existingSecret.key | string | `"client-secret"` | Key of the client secret in that Secret. |
| gateway.google.clientSecret.existingSecret.name | string | `nil` | Name of a Secret you manage that holds the client secret. |
| gateway.google.clientSecret.value | string | `nil` | Secret of the OAuth client, stored in a generated Secret. Ignored when `existingSecret.name` is set. |
| gateway.google.refreshToken.existingSecret.key | string | `"refresh-token"` | Key of the refresh token in that Secret. |
| gateway.google.refreshToken.existingSecret.name | string | `nil` | Name of a Secret you manage that holds the refresh token. A new token is used without a restart. |
| gateway.google.refreshToken.value | string | `nil` | Refresh token `gmail-smtp-gateway authorize` gives, stored in a generated Secret. Ignored when `existingSecret.name` is set. |
| gateway.image.pullPolicy | string | `"IfNotPresent"` | Image pull policy. |
| gateway.image.repository | string | `"ghcr.io/therealm-tech/gmail-smtp-gateway"` | Image repository. |
| gateway.image.tag | string | `nil` | Image tag. Defaults to the chart's `appVersion`. |
| gateway.imagePullSecrets | list | `[]` | Secrets to pull the image with. |
| gateway.log.filter | string | `"info"` | `tracing` filter directive, such as `info` or `gmail_smtp_gateway=debug`. |
| gateway.log.format | string | `"text"` | Log format: `text` or `json`. |
| gateway.maxConnections | int | `16` | Connections served at once, each holding up to one message in memory. The next ones wait. |
| gateway.maxMessageSize | int | `5242880` | Largest message accepted, in bytes. |
| gateway.networkPolicy.enabled | bool | `true` | Create a NetworkPolicy. The server has no login: without one, any pod of the cluster sends as you. |
| gateway.networkPolicy.from | list | `[]` | Peers allowed to connect, as in the `from` of a NetworkPolicy. Empty, nothing can. |
| gateway.nodeSelector | object | `{}` | Node selector of the pods. |
| gateway.podAnnotations | object | `{}` | Annotations of the pods. |
| gateway.podLabels | object | `{}` | Extra labels of the pods. |
| gateway.podSecurityContext.fsGroup | int | `65532` | Group that can read the mounted Secrets. |
| gateway.podSecurityContext.runAsGroup | int | `65532` | Group of the process, the image's. |
| gateway.podSecurityContext.runAsNonRoot | bool | `true` | Refuse to start as root. |
| gateway.podSecurityContext.runAsUser | int | `65532` | User of the process, the image's. |
| gateway.podSecurityContext.seccompProfile.type | string | `"RuntimeDefault"` | Seccomp profile. |
| gateway.priorityClassName | string | `nil` | PriorityClass of the pods. |
| gateway.replicaCount | int | `1` | Number of pods. |
| gateway.resources.limits.ephemeral-storage | string | `"64Mi"` | Ephemeral storage limit. |
| gateway.resources.limits.memory | string | `"256Mi"` | Memory limit. Leave room for `maxConnections` times twice `maxMessageSize`. |
| gateway.resources.requests.cpu | string | `"10m"` | CPU the scheduler reserves. There is no limit: it would only throttle. |
| gateway.resources.requests.ephemeral-storage | string | `"16Mi"` | Ephemeral storage the scheduler reserves, for the logs. |
| gateway.resources.requests.memory | string | `"32Mi"` | Memory the scheduler reserves. |
| gateway.revisionHistoryLimit | int | `3` | Number of old revisions kept for rollback. `0` keeps none. |
| gateway.securityContext.allowPrivilegeEscalation | bool | `false` | Let the process gain privileges. |
| gateway.securityContext.capabilities.drop | list | `["ALL"]` | Linux capabilities to drop. |
| gateway.securityContext.readOnlyRootFilesystem | bool | `true` | Mount the root filesystem read-only. |
| gateway.service.port | int | `587` | Port of the Service. |
| gateway.service.type | string | `"ClusterIP"` | Service type. |
| gateway.serviceAccount.annotations | object | `{}` | Annotations of the ServiceAccount. |
| gateway.serviceAccount.create | bool | `true` | Create a ServiceAccount. |
| gateway.serviceAccount.name | string | `nil` | Name of the ServiceAccount. Defaults to the name of the other objects. |
| gateway.tls.allowPlaintext | bool | `false` | Serve over plaintext when there is no `secretName`. |
| gateway.tls.secretName | string | `nil` | Name of the `kubernetes.io/tls` Secret for STARTTLS, which clients must then use. Required unless `allowPlaintext` is set. A renewed certificate is used without a restart. |
| gateway.tolerations | list | `[]` | Tolerations of the pods. |
| gateway.topologySpreadConstraints | list | `[]` | Topology spread constraints of the pods. |
