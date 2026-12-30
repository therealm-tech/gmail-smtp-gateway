{{- define "gateway.fullname" -}}
{{- if .Values.fullnameOverride -}}
{{- .Values.fullnameOverride | trunc 63 | trimSuffix "-" -}}
{{- else if contains .Chart.Name .Release.Name -}}
{{- .Release.Name | trunc 63 | trimSuffix "-" -}}
{{- else -}}
{{- printf "%s-%s" .Release.Name .Chart.Name | trunc 63 | trimSuffix "-" -}}
{{- end -}}
{{- end -}}

{{- define "gateway.selectorLabels" -}}
app.kubernetes.io/name: {{ .Chart.Name }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{- define "gateway.labels" -}}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" }}
{{ include "gateway.selectorLabels" . }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end -}}

{{- define "gateway.serviceAccountName" -}}
{{- if .Values.gateway.serviceAccount.create -}}
{{- .Values.gateway.serviceAccount.name | default (include "gateway.fullname" .) -}}
{{- else -}}
{{- .Values.gateway.serviceAccount.name | default "default" -}}
{{- end -}}
{{- end -}}

{{/* The Secret and key of a credential: (dict "root" $ "credential" <its values> "key" <its generated key>). */}}
{{- define "gateway.credential" -}}
{{- $existing := .credential.existingSecret -}}
name: {{ $existing.name | default (printf "%s-google" (include "gateway.fullname" .root)) }}
items:
  - key: {{ ternary $existing.key .key (not (empty $existing.name)) }}
    path: {{ .key }}
{{- end -}}

{{- define "gateway.caCertsEnabled" -}}
{{- $existing := .Values.gateway.caCerts.existing -}}
{{- if and $existing.name (not (has $existing.kind (list "ConfigMap" "Secret"))) -}}
{{- fail (printf "gateway.caCerts.existing.kind must be ConfigMap or Secret, got %q" $existing.kind) -}}
{{- end -}}
{{- if or .Values.gateway.caCerts.inline $existing.name -}}true{{- end -}}
{{- end -}}
